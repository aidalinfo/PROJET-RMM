//! Écritures de fichiers sûres : atomiques et privées.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// Écrit `contents` dans `path` de façon atomique : fichier temporaire voisin créé en exclusivité,
/// permissions 0600 sous Unix, synchronisé sur disque, puis renommé par-dessus la cible. Une coupure
/// de courant laisse soit l'ancien contenu, soit le nouveau, jamais un fichier tronqué.
pub(crate) fn write_atomic_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "chemin sans nom de fichier"))?;
    let mut suffix = [0u8; 8];
    getrandom::fill(&mut suffix).map_err(|error| io::Error::other(error.to_string()))?;
    let temporary = dir.join(format!(
        ".{}.{}.tmp",
        file_name.to_string_lossy(),
        hex::encode(suffix)
    ));

    let result = write_then_rename(&temporary, path, dir, contents);
    if result.is_err() {
        match fs::remove_file(&temporary) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(
                path = %temporary.display(),
                %error,
                "fichier temporaire non supprimé"
            ),
        }
    }
    result
}

fn write_then_rename(
    temporary: &Path,
    target: &Path,
    dir: &Path,
    contents: &[u8],
) -> io::Result<()> {
    let mut file = create_private(temporary)?;
    file.write_all(contents)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, target)?;
    sync_dir(dir)
}

/// Crée un fichier nouveau, lisible par son seul propriétaire sous Unix.
pub(crate) fn create_private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Crée un répertoire (et ses parents) réservé à son propriétaire sous Unix.
pub(crate) fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[cfg(unix)]
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_ecriture_remplace_le_contenu_sans_laisser_de_temporaire() {
        let dir = tempfile::tempdir().expect("répertoire temporaire");
        let path = dir.path().join("agent.toml");
        write_atomic_private(&path, b"premier").expect("écriture");
        write_atomic_private(&path, b"second").expect("réécriture");
        assert_eq!(fs::read(&path).expect("lecture"), b"second");
        let entries: Vec<_> = fs::read_dir(dir.path()).expect("liste").collect();
        assert_eq!(entries.len(), 1, "aucun fichier temporaire ne doit rester");
    }

    #[cfg(unix)]
    #[test]
    fn le_fichier_ecrit_est_prive() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("répertoire temporaire");
        let path = dir.path().join("secret");
        write_atomic_private(&path, b"x").expect("écriture");
        let mode = fs::metadata(&path)
            .expect("métadonnées")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
