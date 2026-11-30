//! Répertoires réservés au compte du service (root) et écritures atomiques.
//!
//! La clé de l'agent vit dans [`crate::STATE_DIR`] (0700) en fichier 0600 (S4) ; la configuration,
//! qui porte le jeton d'enrôlement jusqu'au premier enrôlement, dans [`crate::AGENT_DIR`] (0711 :
//! traversable, non listable) en fichier 0600. Un répertoire existant qui appartient à un autre
//! compte, ou qui est un lien symbolique, est **refusé** : sinon un compte local pourrait préparer
//! l'emplacement de la clé.
//!
//! Même code que `rmm-agent-linux` (module `fsutil`), réservé à Linux là-bas : les deux crates
//! système n'ont pas de code commun.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Erreur sur un répertoire ou un fichier de l'agent.
#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("{what} ({path}) : {source}")]
    Io {
        what: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    #[error("{0} appartient au compte {1}, pas au compte du service : refusé")]
    WrongOwner(PathBuf, u32),
    #[error("{0} n'est pas un répertoire (lien symbolique ?) : refusé")]
    NotADirectory(PathBuf),
    #[error("{0} n'est pas un fichier ordinaire (lien symbolique ?) : refusé")]
    NotAFile(PathBuf),
}

/// Droits élargis par [`grant_mode_bits`] : chemin, droits avant et après.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Widened {
    pub path: PathBuf,
    pub before: u32,
    pub after: u32,
}

fn io_error(what: &'static str, path: &Path) -> impl FnOnce(io::Error) -> FsError {
    let path = path.to_owned();
    move |source| FsError::Io { what, path, source }
}

/// Crée `path` (et ses parents) si besoin, vérifie qu'il appartient au compte courant (root pour
/// le service) et lui donne exactement `mode` (0700 pour un répertoire privé).
pub fn ensure_owned_dir(path: &Path, mode: u32) -> Result<(), FsError> {
    fs::create_dir_all(path).map_err(io_error("création du répertoire", path))?;
    let metadata = fs::symlink_metadata(path).map_err(io_error("lecture du répertoire", path))?;
    if !metadata.file_type().is_dir() {
        return Err(FsError::NotADirectory(path.to_owned()));
    }
    let euid = nix::unistd::geteuid().as_raw();
    if metadata.uid() != euid {
        return Err(FsError::WrongOwner(path.to_owned(), metadata.uid()));
    }
    if metadata.permissions().mode() & 0o7777 != mode {
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(io_error("droits du répertoire", path))?;
    }
    Ok(())
}

/// Ajoute les bits `bits` aux droits de `path` s'il en manque, **sans jamais en retirer ni en
/// ajouter d'autres** (réparation des postes installés avec des droits trop fermés). `dir` dit si
/// `path` doit être un répertoire ou un fichier ordinaire. Absent : rien à faire (`None`). Lien
/// symbolique, autre type, ou propriétaire autre que le compte courant : refusé, comme
/// [`ensure_owned_dir`].
pub fn grant_mode_bits(path: &Path, bits: u32, dir: bool) -> Result<Option<Widened>, FsError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(FsError::Io {
                what: "lecture des droits",
                path: path.to_owned(),
                source,
            });
        }
    };
    let file_type = metadata.file_type();
    if dir && !file_type.is_dir() {
        return Err(FsError::NotADirectory(path.to_owned()));
    }
    if !dir && !file_type.is_file() {
        return Err(FsError::NotAFile(path.to_owned()));
    }
    let euid = nix::unistd::geteuid().as_raw();
    if metadata.uid() != euid {
        return Err(FsError::WrongOwner(path.to_owned(), metadata.uid()));
    }
    let before = metadata.permissions().mode() & 0o7777;
    if before & bits == bits {
        return Ok(None);
    }
    let after = before | bits;
    fs::set_permissions(path, fs::Permissions::from_mode(after))
        .map_err(io_error("droits", path))?;
    Ok(Some(Widened {
        path: path.to_owned(),
        before,
        after,
    }))
}

/// Écrit `contents` dans `path` de façon atomique (fichier temporaire voisin créé en exclusivité
/// avec `mode`, synchronisé, puis renommé). Une coupure laisse l'ancien contenu ou le nouveau.
pub fn write_atomic(path: &Path, contents: &[u8], mode: u32) -> Result<(), FsError> {
    let dir = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.subsec_nanos())
        .unwrap_or_default();
    let temporary = dir.join(format!(".{name}.{}.{nanos}.tmp", std::process::id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temporary)?;
        // Le masque de création (umask) a pu retirer des droits : on pose exactement `mode`.
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)?;
        fs::File::open(dir)?.sync_all()
    })();
    if let Err(source) = result {
        if let Err(error) = fs::remove_file(&temporary)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(path = %temporary.display(), %error, "fichier temporaire non supprimé");
        }
        return Err(FsError::Io {
            what: "écriture",
            path: path.to_owned(),
            source,
        });
    }
    Ok(())
}

/// Supprime un fichier ou un répertoire entier ; absent = déjà fait.
pub fn remove_all(path: &Path) -> Result<(), FsError> {
    let result = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(FsError::Io {
            what: "suppression",
            path: path.to_owned(),
            source,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path)
            .expect("métadonnées")
            .permissions()
            .mode()
            & 0o7777
    }

    #[test]
    fn un_repertoire_prive_est_cree_puis_resserre() {
        let dir = tempfile::tempdir().expect("répertoire");
        let state = dir.path().join("Library/Application Support/rmm-agent");
        ensure_owned_dir(&state, 0o700).expect("création");
        assert_eq!(mode(&state), 0o700);
        fs::set_permissions(&state, fs::Permissions::from_mode(0o755)).expect("droits");
        ensure_owned_dir(&state, 0o700).expect("resserrage");
        assert_eq!(mode(&state), 0o700);
    }

    #[test]
    fn un_lien_symbolique_a_la_place_du_repertoire_est_refuse() {
        let dir = tempfile::tempdir().expect("répertoire");
        let target = dir.path().join("ailleurs");
        fs::create_dir(&target).expect("cible");
        let link = dir.path().join("etat");
        std::os::unix::fs::symlink(&target, &link).expect("lien");
        assert!(matches!(
            ensure_owned_dir(&link, 0o700),
            Err(FsError::NotADirectory(_))
        ));
    }

    #[test]
    fn les_bits_manquants_sont_ajoutes_sans_rien_retirer() {
        let dir = tempfile::tempdir().expect("répertoire");
        let agent = dir.path().join("rmm-agent");
        fs::create_dir(&agent).expect("création");
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o700)).expect("droits");
        let widened = grant_mode_bits(&agent, 0o011, true)
            .expect("réparation")
            .expect("élargi");
        assert_eq!((widened.before, widened.after), (0o700, 0o711));
        assert_eq!(mode(&agent), 0o711);
        // Déjà bon : rien à faire, rien de retiré.
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).expect("droits");
        assert_eq!(grant_mode_bits(&agent, 0o011, true).expect("rien"), None);
        assert_eq!(mode(&agent), 0o755);
        // Absent : rien à faire.
        assert_eq!(
            grant_mode_bits(&dir.path().join("absent"), 0o011, true).expect("absent"),
            None
        );
        // Mauvais type : refusé.
        let file = dir.path().join("fichier");
        fs::write(&file, b"x").expect("fichier");
        assert!(matches!(
            grant_mode_bits(&file, 0o011, true),
            Err(FsError::NotADirectory(_))
        ));
        assert!(matches!(
            grant_mode_bits(&agent, 0o055, false),
            Err(FsError::NotAFile(_))
        ));
        let link = dir.path().join("lien");
        std::os::unix::fs::symlink(&file, &link).expect("lien");
        assert!(matches!(
            grant_mode_bits(&link, 0o055, false),
            Err(FsError::NotAFile(_))
        ));
    }

    #[test]
    fn l_ecriture_atomique_pose_le_mode_demande() {
        let dir = tempfile::tempdir().expect("répertoire");
        let path = dir.path().join("agent.toml");
        write_atomic(&path, b"premier", 0o600).expect("écriture");
        write_atomic(&path, b"second", 0o600).expect("réécriture");
        assert_eq!(fs::read(&path).expect("lecture"), b"second");
        assert_eq!(mode(&path), 0o600);
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .expect("liste")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn la_suppression_d_un_chemin_absent_reussit() {
        let dir = tempfile::tempdir().expect("répertoire");
        let tree = dir.path().join("a/b");
        fs::create_dir_all(&tree).expect("arbre");
        fs::write(tree.join("f"), b"x").expect("fichier");
        remove_all(&dir.path().join("a")).expect("suppression");
        assert!(!dir.path().join("a").exists());
        remove_all(&dir.path().join("a")).expect("déjà absent");
    }
}
