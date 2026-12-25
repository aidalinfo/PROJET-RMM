//! Fichiers de l'outil : lecture bornée, écriture sans écrasement, registre remplacé d'un bloc.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rmm_protocol::transition::{self, MAX_DOCUMENT_BYTES};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::ToolError;

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> ToolError + '_ {
    move |error| ToolError::Io(path.display().to_string(), error)
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T, ToolError> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(io(path))?
        .take(MAX_DOCUMENT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io(path))?;
    transition::decode_document(&bytes)
        .map_err(|error| ToolError::Document(path.display().to_string(), error))
}

fn encode<T: Serialize>(path: &Path, value: &T) -> Result<Vec<u8>, ToolError> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| ToolError::Io(path.display().to_string(), error.into()))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), ToolError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io(path))?;
    file.write_all(bytes).map_err(io(path))?;
    file.sync_all().map_err(io(path))
}

/// Crée un fichier ; refuse d'en écraser un.
pub fn create<T: Serialize>(path: &Path, value: &T) -> Result<(), ToolError> {
    write_new(path, &encode(path, value)?)
}

/// Refuse d'avance une sortie déjà présente, avant de toucher au registre.
pub fn expect_absent(path: &Path) -> Result<(), ToolError> {
    match path.try_exists() {
        Ok(false) => Ok(()),
        Ok(true) => Err(io(path)(std::io::ErrorKind::AlreadyExists.into())),
        Err(error) => Err(io(path)(error)),
    }
}

/// Remplace un fichier par renommage : une coupure laisse l'ancien ou le nouveau, jamais un mélange.
pub fn replace<T: Serialize>(path: &Path, value: &T) -> Result<(), ToolError> {
    let mut name = path.as_os_str().to_owned();
    name.push(".nouveau");
    let temporary = PathBuf::from(name);
    // Reste d'un passage interrompu avant le renommage : le registre en place fait foi.
    match fs::remove_file(&temporary) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(io(&temporary)(error)),
    }
    write_new(&temporary, &encode(path, value)?)?;
    fs::rename(&temporary, path).map_err(io(path))?;
    sync_parent(path)
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> Result<(), ToolError> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(io(parent))
}

#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> Result<(), ToolError> {
    Ok(())
}
