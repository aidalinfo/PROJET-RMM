//! Base des comptes par `getpwuid_r` et `getpwnam_r`, pour [`crate::session`] (issue #285).
//!
//! Appel direct, sans passer par `nix` : ces fonctions rendent leur erreur par leur **valeur de
//! retour**, et celles d'Apple ne posent pas forcément `errno`, que `nix` lit pour savoir s'il faut
//! agrandir le tampon. Un nom complet de quelques kilooctets suffisait alors à rendre un compte
//! illisible.

use std::ffi::{CStr, CString, c_char, c_int};

/// Première taille du tampon.
const BUFFER_MIN: usize = 16 * 1024;
/// Taille au-delà de laquelle le compte est déclaré illisible.
const BUFFER_MAX: usize = 1024 * 1024;

/// Compte de la base des comptes du système.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
}

/// Compte `uid` ; `Ok(None)` : inconnu.
pub fn by_uid(uid: u32) -> Result<Option<Account>, String> {
    lookup(|entry, buffer, size, found| {
        // SAFETY: `lookup` fournit une entrée, un tampon de `size` octets et un résultat valides
        // pendant l'appel.
        unsafe { libc::getpwuid_r(uid, entry, buffer, size, found) }
    })
}

/// Compte `name` ; `Ok(None)` : inconnu.
pub fn by_name(name: &str) -> Result<Option<Account>, String> {
    let name = CString::new(name).map_err(|_| "nom de compte invalide".to_owned())?;
    lookup(|entry, buffer, size, found| {
        // SAFETY: idem, et `name` est une chaîne C valide pendant l'appel.
        unsafe { libc::getpwnam_r(name.as_ptr(), entry, buffer, size, found) }
    })
}

/// Appelle `call` (entrée, tampon, taille, résultat → code d'erreur) en doublant le tampon tant
/// qu'il rend `ERANGE`. `call` suit le contrat de `getpwuid_r`.
fn lookup(
    mut call: impl FnMut(*mut libc::passwd, *mut c_char, usize, *mut *mut libc::passwd) -> c_int,
) -> Result<Option<Account>, String> {
    let mut size = BUFFER_MIN;
    loop {
        let mut buffer = vec![0u8; size];
        // SAFETY: `passwd` ne contient que des entiers et des pointeurs : tout à zéro est valide.
        let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found = std::ptr::null_mut();
        let code = call(&mut entry, buffer.as_mut_ptr().cast(), size, &mut found);
        if code == libc::ERANGE && size < BUFFER_MAX {
            size *= 2;
            continue;
        }
        if code != 0 {
            let error = std::io::Error::from_raw_os_error(code);
            return Err(format!("base des comptes illisible ({error})"));
        }
        if found.is_null() {
            return Ok(None);
        }
        if entry.pw_name.is_null() {
            return Err("compte sans nom dans la base des comptes".to_owned());
        }
        // SAFETY: en cas de succès, `pw_name` est une chaîne C placée dans `buffer`, toujours vivant.
        let name = unsafe { CStr::from_ptr(entry.pw_name) }
            .to_str()
            .map_err(|_| "nom de compte illisible (UTF-8 attendu)".to_owned())?
            .to_owned();
        return Ok(Some(Account {
            name,
            uid: entry.pw_uid,
            gid: entry.pw_gid,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `getpwuid_r` simulé, à la façon d'Apple : `ERANGE` en valeur de retour, `errno` à zéro, tant
    /// que le tampon ne fait pas `needed` octets. Rend aussi les tailles essayées.
    fn lookup_needing(needed: usize) -> (Result<Option<Account>, String>, Vec<usize>) {
        let mut sizes = Vec::new();
        let found = lookup(|entry, buffer, size, found| {
            sizes.push(size);
            nix::errno::Errno::clear();
            if size < needed {
                return libc::ERANGE;
            }
            let name = c"alice".to_bytes_with_nul();
            // SAFETY: `lookup` fournit des pointeurs valides et un tampon d'au moins 16 Kio.
            unsafe {
                std::ptr::copy_nonoverlapping(name.as_ptr().cast(), buffer, name.len());
                (*entry).pw_name = buffer;
                (*entry).pw_uid = 501;
                (*entry).pw_gid = 20;
                *found = entry;
            }
            0
        });
        (found, sizes)
    }

    #[test]
    fn un_compte_volumineux_agrandit_le_tampon_sans_lire_errno() {
        let alice = Account {
            name: "alice".into(),
            uid: 501,
            gid: 20,
        };
        let kib = 1024;
        let (found, sizes) = lookup_needing(5000);
        assert_eq!((found, sizes), (Ok(Some(alice.clone())), vec![16 * kib]));
        let (found, sizes) = lookup_needing(40 * kib);
        assert_eq!(found, Ok(Some(alice.clone())));
        assert_eq!(sizes, [16 * kib, 32 * kib, 64 * kib]);
        assert_eq!(lookup_needing(BUFFER_MAX).0, Ok(Some(alice)));
    }

    #[test]
    fn un_compte_demesure_est_une_erreur_et_la_recherche_s_arrete() {
        let (found, sizes) = lookup_needing(BUFFER_MAX + 1);
        assert!(found.is_err(), "{found:?}");
        assert_eq!(sizes.last(), Some(&BUFFER_MAX));
    }

    #[test]
    fn l_erreur_est_la_valeur_de_retour() {
        let failed = lookup(|_, _, _, _| {
            nix::errno::Errno::clear();
            libc::EIO
        });
        assert!(failed.is_err(), "{failed:?}");
        assert_eq!(lookup(|_, _, _, _| 0), Ok(None));
    }

    #[test]
    fn la_base_du_systeme_se_lit_dans_les_deux_sens() {
        // root existe sous Linux comme sous macOS.
        let root = by_uid(0).expect("base").expect("root");
        assert_eq!((root.name.as_str(), root.uid, root.gid), ("root", 0, 0));
        assert_eq!(by_name("root"), Ok(Some(root)));
        assert_eq!(by_name("rmm-compte-absent"), Ok(None));
        assert!(by_name("a\0b").is_err());
    }
}
