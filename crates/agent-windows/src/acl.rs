//! Listes de contrôle d'accès des fichiers et répertoires de l'agent (Windows).
//!
//! Les descripteurs sont écrits en SDDL ([`crate::sddl`]) puis convertis par le système. Un fichier
//! ou un répertoire est **créé** avec son descripteur (aucun instant où il hériterait des droits du
//! parent) ; un répertoire déjà présent reçoit le descripteur après coup.

use std::fs::File;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GENERIC_READ, GENERIC_WRITE, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
};
use windows::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE,
};
use windows::core::{BOOL, Owned, PCWSTR};

use crate::SystemError;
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

/// Crée `path` (et ses parents) ; le répertoire final reçoit le descripteur `sddl`, qu'il soit créé
/// ici ou déjà présent.
pub(crate) fn ensure_dir(path: &Path, sddl: &str) -> Result<(), SystemError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| io_error("CreateDirectoryW", &error))?;
    }
    let descriptor = SecurityDescriptor::from_sddl(sddl)?;
    let attributes = descriptor.attributes();
    let wide = to_wide(&path.to_string_lossy());
    // SAFETY : chemin terminé par un zéro et attributs vivants pendant l'appel.
    match unsafe { CreateDirectoryW(PCWSTR::from_raw(wide.as_ptr()), Some(&attributes)) } {
        Ok(()) => Ok(()),
        Err(error) if error.code() == ERROR_ALREADY_EXISTS.to_hresult() => apply(path, &descriptor),
        Err(error) => Err(SystemError::from_windows("CreateDirectoryW", &error)),
    }
}

fn apply(path: &Path, descriptor: &SecurityDescriptor) -> Result<(), SystemError> {
    let dacl = descriptor.dacl()?;
    let wide = to_wide(&path.to_string_lossy());
    // SAFETY : chemin terminé par un zéro et liste vivante (portée par `descriptor`) pendant l'appel.
    let status = unsafe {
        SetNamedSecurityInfoW(
            PCWSTR::from_raw(wide.as_ptr()),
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
        Err(SystemError::from_win32("SetNamedSecurityInfoW", status.0))
    }
}

/// Crée un fichier **nouveau** (échoue s'il existe) avec le descripteur `sddl`, ouvert en écriture.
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
            FILE_ATTRIBUTE_NORMAL,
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
