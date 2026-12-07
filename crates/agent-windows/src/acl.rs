//! Listes de contrôle d'accès des fichiers et répertoires de l'agent (Windows).
//!
//! Les descripteurs sont écrits en SDDL ([`crate::sddl`]) puis convertis par le système. Un fichier
//! ou un répertoire est **créé** avec son descripteur (aucun instant où il hériterait des droits du
//! parent).
//!
//! Un répertoire privé **déjà présent** n'est jamais cru sur parole : il est ouvert sans suivre les
//! points d'analyse (`FILE_FLAG_OPEN_REPARSE_POINT`), ses faits (répertoire, point d'analyse,
//! propriétaire) sont relevés **sur le handle**, jugés par [`crate::sddl::check_private_dir`], puis
//! la liste de contrôle d'accès protégée est reposée sur ce même handle (pas de nouvelle résolution
//! du chemin entre la vérification et l'écriture). Un répertoire refusé fait échouer l'opération :
//! l'agent ne le reprend pas (voir [`crate::sddl::check_private_dir`]).

use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf};

use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_FILE_OBJECT, SetSecurityInfo,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ACCESS_RIGHTS,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_NONE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFileInformationByHandle, OPEN_EXISTING, READ_CONTROL, WRITE_DAC,
};
use windows::core::{BOOL, Owned, PCWSTR, PWSTR};

use crate::SystemError;
use crate::sddl::{self, ObjectFacts, UntrustedObject};
use crate::wide::to_wide;

/// Descripteur de sécurité alloué par le système, libéré par `LocalFree`.
pub(crate) struct SecurityDescriptor {
    raw: Owned<HLOCAL>,
}

impl SecurityDescriptor {
    pub(crate) fn from_sddl(sddl: &str) -> Result<Self, SystemError> {
        let wide = to_wide(sddl);
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY : chaîne terminée par un zéro, vivante pendant l'appel ; le descripteur rendu est
        // aussitôt confié à `Owned<HLOCAL>` (libéré par `LocalFree`).
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR::from_raw(wide.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(|error| {
            SystemError::from_windows(
                "ConvertStringSecurityDescriptorToSecurityDescriptorW",
                &error,
            )
        })?;
        // SAFETY : le pointeur vient de LocalAlloc (contrat de la fonction ci-dessus).
        let raw = unsafe { Owned::new(HLOCAL(descriptor.0)) };
        Ok(Self { raw })
    }

    fn as_ptr(&self) -> *mut core::ffi::c_void {
        (*self.raw).0
    }

    /// Attributs de sécurité d'une création d'objet (non héritables).
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.as_ptr(),
            bInheritHandle: BOOL(0),
        }
    }

    /// Liste de contrôle d'accès discrétionnaire du descripteur.
    fn dacl(&self) -> Result<*mut ACL, SystemError> {
        let mut present = BOOL(0);
        let mut defaulted = BOOL(0);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        // SAFETY : descripteur valide pendant la durée de vie de `self` ; sorties locales.
        unsafe {
            GetSecurityDescriptorDacl(
                PSECURITY_DESCRIPTOR(self.as_ptr()),
                &mut present,
                &mut dacl,
                &mut defaulted,
            )
        }
        .map_err(|error| SystemError::from_windows("GetSecurityDescriptorDacl", &error))?;
        if !present.as_bool() || dacl.is_null() {
            return Err(SystemError::other(
                "GetSecurityDescriptorDacl",
                "descripteur sans liste de contrôle d'accès",
            ));
        }
        Ok(dacl)
    }
}

/// Crée ou valide le répertoire privé `path` ([`sddl::PRIVATE_DIR`] : `SYSTEM` et administrateurs,
/// propriétaire `Administrateurs`).
///
/// Sous [`crate::DATA_DIR`], **chaque niveau** est traité dans l'ordre, de `DATA_DIR` jusqu'à
/// `path` : créé avec le descripteur s'il manque, sinon vérifié (vrai répertoire, propriétaire
/// `SYSTEM` ou administrateurs) ; puis la liste protégée est reposée. Un niveau vérifié ne peut
/// plus être remplacé par un utilisateur (il ne peut ni le renommer ni écrire dedans), le suivant
/// est donc ouvert dans un parent sûr. Un composant `..` est refusé.
///
/// Hors de `DATA_DIR` (répertoire d'état configuré ailleurs par l'administrateur), seuls les
/// parents sont créés sans contrôle ; le répertoire final suit la même règle.
pub(crate) fn ensure_private_dir(path: &Path) -> Result<(), SystemError> {
    let descriptor = SecurityDescriptor::from_sddl(sddl::PRIVATE_DIR)?;
    for level in private_levels(path)? {
        ensure_level(&level, &descriptor)?;
    }
    Ok(())
}

/// Crée ou valide le répertoire d'installation des binaires `path` ([`sddl::INSTALL_DIR`], #16) :
/// créé avec son descripteur s'il manque ; déjà présent, il doit être un vrai répertoire (pas un
/// point d'analyse) appartenant à `SYSTEM` ou aux administrateurs, et **tout son contenu** suit la
/// même règle ; puis la liste protégée est reposée sur le handle vérifié. Un répertoire préparé
/// par un autre compte (volume `C:` de données inscriptible, par exemple) fait échouer
/// l'installation : le binaire lancé en `SYSTEM` n'y est jamais copié.
pub(crate) fn ensure_install_dir(path: &Path) -> Result<(), SystemError> {
    let descriptor = SecurityDescriptor::from_sddl(sddl::INSTALL_DIR)?;
    ensure_level(path, &descriptor)?;
    check_private_tree(path)
}

/// Niveaux à sécuriser, du plus haut au plus profond.
fn private_levels(path: &Path) -> Result<Vec<PathBuf>, SystemError> {
    let data_dir = Path::new(crate::DATA_DIR);
    let Ok(rest) = path.strip_prefix(data_dir) else {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| io_error("CreateDirectoryW", &error))?;
        }
        return Ok(vec![path.to_owned()]);
    };
    let mut current = data_dir.to_owned();
    let mut levels = vec![current.clone()];
    for component in rest.components() {
        let Component::Normal(name) = component else {
            return Err(SystemError::other(
                "répertoire privé",
                format!("composant interdit dans {}", path.display()),
            ));
        };
        current.push(name);
        levels.push(current.clone());
    }
    Ok(levels)
}

fn ensure_level(path: &Path, descriptor: &SecurityDescriptor) -> Result<(), SystemError> {
    let attributes = descriptor.attributes();
    let wide = to_wide(&path.to_string_lossy());
    // SAFETY : chemin terminé par un zéro et attributs vivants pendant l'appel.
    match unsafe { CreateDirectoryW(PCWSTR::from_raw(wide.as_ptr()), Some(&attributes)) } {
        Ok(()) => {}
        // Déjà présent (ou point d'analyse portant ce nom) : vérifié ci-dessous, jamais cru.
        Err(error) if error.code() == ERROR_ALREADY_EXISTS.to_hresult() => {}
        Err(error) => return Err(SystemError::from_windows("CreateDirectoryW", &error)),
    }
    // Un refus d'accès à l'ouverture (liste de contrôle posée par un autre propriétaire) est une
    // erreur : la vérification n'est jamais sautée.
    let handle = open_no_follow(path, READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES)?;
    let facts = object_facts(&handle)?;
    sddl::check_private_dir(path, &facts).map_err(untrusted)?;
    set_protected_dacl(&handle, descriptor)
}

/// Vérifie, récursivement, que tout le contenu du répertoire privé `dir` (déjà validé) appartient
/// à `SYSTEM` ou aux administrateurs et ne contient aucun point d'analyse. Sert à l'installation
/// quand le répertoire existait déjà : un fichier déposé par un autre compte (à l'époque où le
/// répertoire lui était ouvert) garderait son droit implicite de modifier sa liste de contrôle.
pub(crate) fn check_private_tree(dir: &Path) -> Result<(), SystemError> {
    let entries = std::fs::read_dir(dir).map_err(|error| io_error("FindFirstFileW", &error))?;
    for entry in entries {
        let path = entry
            .map_err(|error| io_error("FindNextFileW", &error))?
            .path();
        let handle = open_no_follow(&path, READ_CONTROL | FILE_READ_ATTRIBUTES)?;
        let facts = object_facts(&handle)?;
        sddl::check_private_entry(&path, &facts).map_err(untrusted)?;
        drop(handle);
        if facts.directory {
            check_private_tree(&path)?;
        }
    }
    Ok(())
}

fn untrusted(error: UntrustedObject) -> SystemError {
    SystemError::other("vérification du répertoire de l'agent", error.to_string())
}

/// Ouvre un fichier ou un répertoire existant **sans suivre** un point d'analyse final.
fn open_no_follow(path: &Path, access: FILE_ACCESS_RIGHTS) -> Result<OwnedHandle, SystemError> {
    let wide = to_wide(&path.to_string_lossy());
    // SAFETY : chemin terminé par un zéro, vivant pendant l'appel ; le handle rendu est aussitôt
    // confié à `OwnedHandle`.
    let handle = unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide.as_ptr()),
            access.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(|error| SystemError {
        call: "CreateFileW",
        code: error.code().0 as u32,
        message: format!("ouverture de {} : {}", path.display(), error.message()),
    })?;
    // SAFETY : handle valide, possédé par nous seuls.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

/// Attributs et propriétaire de l'objet ouvert par `handle`.
fn object_facts(handle: &OwnedHandle) -> Result<ObjectFacts, SystemError> {
    let raw = HANDLE(handle.as_raw_handle());
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY : handle ouvert pendant l'appel ; sortie locale.
    unsafe { GetFileInformationByHandle(raw, &mut information) }
        .map_err(|error| SystemError::from_windows("GetFileInformationByHandle", &error))?;
    let attributes = information.dwFileAttributes;

    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY : handle ouvert avec READ_CONTROL ; sorties locales. Le propriétaire pointe dans le
    // descripteur, libéré par `LocalFree` (Owned) après la conversion du SID.
    let status = unsafe {
        GetSecurityInfo(
            raw,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        )
    };
    if !status.is_ok() {
        return Err(SystemError::from_win32("GetSecurityInfo", status.0));
    }
    // SAFETY : descripteur alloué par LocalAlloc (contrat de GetSecurityInfo).
    let _descriptor = unsafe { Owned::new(HLOCAL(descriptor.0)) };
    if owner.0.is_null() {
        return Err(SystemError::other(
            "GetSecurityInfo",
            "objet sans propriétaire",
        ));
    }
    let owner_sid = sid_to_string(owner)?;
    Ok(ObjectFacts {
        directory: attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
        reparse_point: attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0,
        owner_sid,
    })
}

/// SID textuel (`S-1-…`).
fn sid_to_string(sid: PSID) -> Result<String, SystemError> {
    let mut text = PWSTR::null();
    // SAFETY : SID valide pendant l'appel (porté par le descripteur de l'appelant) ; la chaîne
    // rendue est libérée par `LocalFree` (Owned).
    unsafe { ConvertSidToStringSidW(sid, &mut text) }
        .map_err(|error| SystemError::from_windows("ConvertSidToStringSidW", &error))?;
    // SAFETY : chaîne allouée par LocalAlloc, confiée à `Owned` qui la libère.
    let _owned = unsafe { Owned::new(HLOCAL(text.0.cast())) };
    // SAFETY : chaîne terminée par un zéro, valide jusqu'à la libération par `_owned`.
    unsafe { text.to_string() }
        .map_err(|_| SystemError::other("ConvertSidToStringSidW", "SID non UTF-16"))
}

/// Pose la liste de contrôle d'accès protégée de `descriptor` sur l'objet ouvert par `handle`.
fn set_protected_dacl(
    handle: &OwnedHandle,
    descriptor: &SecurityDescriptor,
) -> Result<(), SystemError> {
    let dacl = descriptor.dacl()?;
    // SAFETY : handle ouvert avec WRITE_DAC ; liste vivante (portée par `descriptor`) pendant
    // l'appel.
    let status = unsafe {
        SetSecurityInfo(
            HANDLE(handle.as_raw_handle()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(dacl.cast_const()),
            None,
        )
    };
    if status.is_ok() {
        Ok(())
    } else {
        Err(SystemError::from_win32("SetSecurityInfo", status.0))
    }
}

/// Crée un fichier **nouveau** (échoue s'il existe, y compris si un lien porte déjà ce nom) avec le
/// descripteur `sddl`, ouvert en écriture.
pub(crate) fn create_file(path: &Path, sddl: &str) -> Result<File, SystemError> {
    let descriptor = SecurityDescriptor::from_sddl(sddl)?;
    let attributes = descriptor.attributes();
    let wide = to_wide(&path.to_string_lossy());
    // SAFETY : chemin et attributs vivants pendant l'appel ; le handle rendu est aussitôt confié à
    // `OwnedHandle`, puis à `File`.
    let handle = unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide.as_ptr()),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_NONE,
            Some(&attributes),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(|error| SystemError::from_windows("CreateFileW", &error))?;
    // SAFETY : handle valide, possédé par nous seuls.
    Ok(File::from(unsafe {
        OwnedHandle::from_raw_handle(handle.0)
    }))
}

pub(crate) fn io_error(call: &'static str, error: &std::io::Error) -> SystemError {
    match error.raw_os_error() {
        Some(code) => SystemError::from_win32(call, code as u32),
        None => SystemError::other(call, error.to_string()),
    }
}
