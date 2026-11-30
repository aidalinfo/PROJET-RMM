//! Blocs (fermetures C d'Apple) construits à la main, pour les gestionnaires de fin des API
//! asynchrones (`completionHandler:` de ScreenCaptureKit), sans crate ni lien vers un framework.
//!
//! Disposition binaire (« Block Implementation Specification » de Clang) : un littéral
//! `{ isa, flags, reserved, invoke, descriptor, … captures }`. Le littéral est construit **sur la
//! pile** (`isa = _NSConcreteStackBlock`, résolu dans `libSystem`) ; l'API qui garde le bloc pour
//! plus tard le **copie** (`_Block_copy`) avant de rendre la main : la copie appelle notre fonction
//! de copie, qui prend une référence de plus sur le contexte (un `Arc`), et sa libération appelle
//! notre fonction de destruction, qui la rend. Le contexte vit donc tant qu'une copie existe, même
//! si l'appel attendu arrive après le délai d'attente de l'appelant.
//!
//! Tous les gestionnaires utilisés ont deux arguments pointeurs (`void (^)(id, NSError *)`,
//! `void (^)(CMSampleBufferRef, NSError *)`).

use std::ffi::c_void;
use std::sync::Arc;

/// Le descripteur a des fonctions de copie et de destruction (`BLOCK_HAS_COPY_DISPOSE`).
const BLOCK_HAS_COPY_DISPOSE: i32 = 1 << 25;

/// Code appelé par le bloc avec ses deux arguments.
type Callback = Box<dyn Fn(*mut c_void, *mut c_void) + Send + Sync>;

#[repr(C)]
struct Descriptor {
    reserved: usize,
    size: usize,
    copy: unsafe extern "C" fn(*mut Literal, *const Literal),
    dispose: unsafe extern "C" fn(*const Literal),
}

#[repr(C)]
struct Literal {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*const Literal, *mut c_void, *mut c_void),
    descriptor: *const Descriptor,
    /// Capture : une référence sur le contexte (`Arc::into_raw`).
    context: *const Callback,
}

static DESCRIPTOR: Descriptor = Descriptor {
    reserved: 0,
    size: size_of::<Literal>(),
    copy: copy_helper,
    dispose: dispose_helper,
};

/// Appel du bloc (par le système, sur un fil quelconque).
unsafe extern "C" fn invoke(block: *const Literal, first: *mut c_void, second: *mut c_void) {
    // SAFETY: `block` est une copie vivante de notre littéral (le système l'appelle par elle) ;
    // son contexte est tenu par cette copie jusqu'à sa destruction.
    let callback = unsafe { &*(*block).context };
    callback(first, second);
}

/// Copie du bloc (`_Block_copy`) : la copie tient sa propre référence sur le contexte.
unsafe extern "C" fn copy_helper(_destination: *mut Literal, source: *const Literal) {
    // SAFETY: `source` est un littéral vivant dont le contexte vient de `Arc::into_raw` et a au
    // moins une référence (celle du littéral source).
    unsafe { Arc::increment_strong_count((*source).context) };
}

/// Destruction d'une copie (`_Block_release`) : rend sa référence.
unsafe extern "C" fn dispose_helper(block: *const Literal) {
    // SAFETY: `block` est une copie dont la référence a été prise par `copy_helper`.
    unsafe { Arc::decrement_strong_count((*block).context) };
}

/// Bloc à deux arguments pointeurs, construit sur la pile. À passer (par [`StackBlock::as_id`])
/// à une API qui le copie si elle le garde ; il doit vivre pendant tout l'appel.
pub struct StackBlock {
    literal: Literal,
}

impl StackBlock {
    /// Bloc qui appelle `callback` ; `stack_isa` : adresse de `_NSConcreteStackBlock`.
    pub fn new(
        stack_isa: *const c_void,
        callback: impl Fn(*mut c_void, *mut c_void) + Send + Sync + 'static,
    ) -> Self {
        let context: Arc<Callback> = Arc::new(Box::new(callback));
        Self {
            literal: Literal {
                isa: stack_isa,
                flags: BLOCK_HAS_COPY_DISPOSE,
                reserved: 0,
                invoke,
                descriptor: &DESCRIPTOR,
                context: Arc::into_raw(context),
            },
        }
    }

    /// Le bloc, comme objet Objective-C (argument d'un message).
    pub fn as_id(&self) -> *mut c_void {
        (&raw const self.literal).cast_mut().cast()
    }
}

impl Drop for StackBlock {
    fn drop(&mut self) {
        // SAFETY: le contexte vient de `Arc::into_raw` dans `new` ; cette référence (celle du
        // littéral sur la pile) est rendue une seule fois. Les copies tiennent les leurs.
        drop(unsafe { Arc::from_raw(self.literal.context) });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Reproduit ce que fait `_Block_copy` d'un bloc de pile : copie mémoire, puis fonction de
    /// copie du descripteur ; puis l'appel et la destruction de la copie.
    #[test]
    fn la_copie_garde_le_contexte_vivant_apres_le_bloc_de_pile() {
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let isa = 0x1000 as *const c_void;
        let block = {
            let calls = Arc::clone(&calls);
            let seen = Arc::clone(&seen);
            StackBlock::new(isa, move |first, second| {
                calls.fetch_add(1, Ordering::SeqCst);
                if let Ok(mut seen) = seen.lock() {
                    seen.push((first as usize, second as usize));
                }
            })
        };
        assert_eq!(block.literal.isa, isa);
        assert_eq!(block.literal.flags, BLOCK_HAS_COPY_DISPOSE);

        // `_Block_copy`.
        // SAFETY: copie bit à bit du littéral, comme le runtime, puis sa fonction de copie.
        let copy = Box::new(unsafe { std::ptr::read(&raw const block.literal) });
        // SAFETY: le descripteur est le nôtre ; source et destination sont vivantes.
        unsafe {
            ((*block.literal.descriptor).copy)(
                (&raw const *copy).cast_mut(),
                &raw const block.literal,
            );
        }
        // Le bloc de pile disparaît (fin de l'appel de l'API) : la copie reste utilisable.
        drop(block);
        assert_eq!(Arc::strong_count(&calls), 2, "contexte tenu par la copie");

        // SAFETY: la copie est vivante et tient son contexte.
        unsafe { (copy.invoke)(&raw const *copy, 0x10 as *mut c_void, 0x20 as *mut c_void) };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(*seen.lock().expect("relevé"), vec![(0x10, 0x20)]);

        // `_Block_release` de la copie : le contexte (et la fermeture) est libéré.
        // SAFETY: destruction unique de la copie.
        unsafe { ((*copy.descriptor).dispose)(&raw const *copy) };
        assert_eq!(Arc::strong_count(&calls), 1, "fermeture libérée");
    }

    #[test]
    fn un_bloc_jamais_copie_libere_son_contexte() {
        let marker = Arc::new(());
        let block = {
            let marker = Arc::clone(&marker);
            StackBlock::new(std::ptr::null(), move |_, _| {
                let _keep = &marker;
            })
        };
        assert_eq!(Arc::strong_count(&marker), 2);
        assert!(!block.as_id().is_null());
        drop(block);
        assert_eq!(Arc::strong_count(&marker), 1);
    }

    #[test]
    fn disposition_binaire_du_litteral() {
        // isa, flags + reserved, invoke, descriptor, contexte : 5 mots sur 64 bits.
        assert_eq!(size_of::<Literal>(), 5 * size_of::<usize>());
        assert_eq!(DESCRIPTOR.size, size_of::<Literal>());
        assert_eq!(
            std::mem::offset_of!(Literal, invoke),
            2 * size_of::<usize>()
        );
        assert_eq!(
            std::mem::offset_of!(Literal, descriptor),
            3 * size_of::<usize>()
        );
    }
}
