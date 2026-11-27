//! Journal du démon : un fichier borné, avec rotation par taille.
//!
//! Sous launchd, la sortie d'erreur d'un démon ne va nulle part sauf `StandardErrorPath`, et un
//! fichier ouvert par launchd ne se fait pas tourner (launchd garde le descripteur : `newsyslog`
//! renommerait le fichier sous l'agent, qui continuerait d'écrire dans l'ancien). L'agent écrit donc
//! lui-même dans [`crate::LOG_DIR`]`/agent.log` ; au-delà de [`MAX_BYTES`], le fichier devient
//! `agent.log.1` (le précédent `agent.log.1` devient `agent.log.2`, etc.), et [`KEPT_FILES`]
//! anciens fichiers au plus sont gardés : le journal tient en `(KEPT_FILES + 1) × MAX_BYTES`.
//!
//! Le journal ne contient aucun secret (le jeton d'enrôlement n'est jamais journalisé par le cœur).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Taille au-delà de laquelle le fichier courant est mis de côté.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// Anciens fichiers gardés.
pub const KEPT_FILES: u32 = 4;
/// Nom du fichier courant.
pub const FILE_NAME: &str = "agent.log";

/// Fichier de journal avec rotation ; à envelopper dans un `Mutex` pour `tracing-subscriber`.
#[derive(Debug)]
pub struct RotatingLog {
    dir: PathBuf,
    max_bytes: u64,
    kept: u32,
    file: File,
    size: u64,
}

impl RotatingLog {
    /// Ouvre (ou crée) `dir/agent.log` en ajout. Le répertoire est créé en 0755 et doit appartenir
    /// au compte du service ; le fichier est en 0640.
    pub fn open(dir: &Path) -> io::Result<Self> {
        Self::with_limits(dir, MAX_BYTES, KEPT_FILES)
    }

    /// Limites données (tests).
    pub fn with_limits(dir: &Path, max_bytes: u64, kept: u32) -> io::Result<Self> {
        crate::fsutil::ensure_owned_dir(dir, 0o755).map_err(io::Error::other)?;
        let (file, size) = open_current(dir)?;
        Ok(Self {
            dir: dir.to_owned(),
            max_bytes: max_bytes.max(1),
            kept,
            file,
            size,
        })
    }

    fn path(dir: &Path, index: u32) -> PathBuf {
        if index == 0 {
            dir.join(FILE_NAME)
        } else {
            dir.join(format!("{FILE_NAME}.{index}"))
        }
    }

    /// Décale `agent.log.N` vers `agent.log.N+1` (le plus ancien est supprimé), puis rouvre un
    /// fichier courant vide.
    fn rotate(&mut self) -> io::Result<()> {
        self.file.flush()?;
        if self.kept == 0 {
            self.file.set_len(0)?;
            self.size = 0;
            return Ok(());
        }
        remove_if_present(&Self::path(&self.dir, self.kept))?;
        for index in (0..self.kept).rev() {
            let from = Self::path(&self.dir, index);
            match fs::rename(&from, Self::path(&self.dir, index + 1)) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        let (file, size) = open_current(&self.dir)?;
        self.file = file;
        self.size = size;
        Ok(())
    }
}

fn open_current(dir: &Path) -> io::Result<(File, u64)> {
    let path = RotatingLog::path(dir, 0);
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o640)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)?;
    file.set_permissions(fs::Permissions::from_mode(0o640))?;
    let size = file.metadata()?.len();
    Ok((file, size))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

impl Write for RotatingLog {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.size > 0 && self.size.saturating_add(buf.len() as u64) > self.max_bytes {
            self.rotate()?;
        }
        let written = self.file.write(buf)?;
        self.size = self.size.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("liste")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn le_journal_tourne_par_taille_et_garde_un_nombre_borne_de_fichiers() {
        let dir = tempfile::tempdir().expect("répertoire");
        let logs = dir.path().join("Logs/rmm-agent");
        let mut log = RotatingLog::with_limits(&logs, 100, 2).expect("ouverture");
        for i in 0..20 {
            log.write_all(format!("ligne {i:02} du journal de l'agent\n").as_bytes())
                .expect("écriture");
        }
        log.flush().expect("vidage");
        assert_eq!(names(&logs), ["agent.log", "agent.log.1", "agent.log.2"]);
        for name in names(&logs) {
            let size = fs::metadata(logs.join(&name)).expect("taille").len();
            assert!(size <= 100, "{name} : {size} octets");
        }
        let current = fs::read_to_string(logs.join("agent.log")).expect("lecture");
        assert!(
            current.ends_with("ligne 19 du journal de l'agent\n"),
            "{current}"
        );
        let mode = fs::metadata(logs.join("agent.log"))
            .expect("méta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o640);
    }

    #[test]
    fn la_reouverture_reprend_la_taille_du_fichier_courant() {
        let dir = tempfile::tempdir().expect("répertoire");
        {
            let mut log = RotatingLog::with_limits(dir.path(), 50, 1).expect("ouverture");
            log.write_all(&[b'a'; 40]).expect("écriture");
        }
        let mut log = RotatingLog::with_limits(dir.path(), 50, 1).expect("réouverture");
        log.write_all(&[b'b'; 20]).expect("écriture");
        assert_eq!(names(dir.path()), ["agent.log", "agent.log.1"]);
        assert_eq!(
            fs::read(dir.path().join("agent.log.1")).expect("ancien"),
            vec![b'a'; 40]
        );
        assert_eq!(
            fs::read(dir.path().join("agent.log")).expect("courant"),
            vec![b'b'; 20]
        );
    }

    #[test]
    fn sans_fichier_garde_le_journal_est_vide_a_la_limite() {
        let dir = tempfile::tempdir().expect("répertoire");
        let mut log = RotatingLog::with_limits(dir.path(), 10, 0).expect("ouverture");
        log.write_all(b"0123456789").expect("écriture");
        log.write_all(b"abc").expect("écriture");
        assert_eq!(names(dir.path()), ["agent.log"]);
        assert_eq!(
            fs::read(dir.path().join("agent.log")).expect("lecture"),
            b"abc"
        );
    }
}
