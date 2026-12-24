//! Accès disque du transfert de fichiers : opérations **bloquantes**, à lancer hors de la boucle
//! asynchrone (`spawn_blocking`). Politique : `docs/adr/0008-transfert-de-fichiers.md`.
//!
//! Tout chemin reçu passe d'abord les règles lexicales de [`PathFlavor`], puis il est canonisé par
//! le système. Pour écrire, lire ou supprimer, le chemin demandé doit **déjà** être canonique : s'il
//! passe par un lien, une jonction, un nom court ou une autre casse, la demande est refusée avec le
//! chemin canonique ([`FilesErrorCode::Redirected`]), que la console peut redemander en
//! connaissance de cause. La cible elle-même n'est jamais un lien (ni lue, ni écrite, ni supprimée à
//! travers). Seule la liste d'un répertoire suit les liens, et rend alors le chemin canonique.
//!
//! Écriture : un fichier temporaire caché `.rmm-<transfert>.part`, voisin de la cible (même volume,
//! donc renommage atomique), créé en exclusivité (`create_new` : jamais à travers un lien posé
//! d'avance), haché au fil de l'eau, synchronisé sur disque, puis renommé seulement si la taille et
//! l'empreinte sont celles attendues. Sous Unix, un écrasement garde les droits du fichier remplacé
//! (module `rights`). Une coupure le garde pour la reprise ; un échec d'intégrité,
//! un abandon ou une erreur le suppriment. À la reprise, il n'est rouvert que si c'est bien le fichier
//! laissé par l'agent, contrôlé sur le descripteur avant toute modification ([`OpenKept`]).

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use rmm_protocol::files::path::{PathError, PathFlavor};
use rmm_protocol::files::{
    DirectoryListing, EntryKind, FILE_CHUNK_BYTES, FileDigest, FileEntry, FileTransfer, FilesError,
    FilesErrorCode, MAX_LISTING_ENTRIES, MAX_LISTING_TEXT_BYTES, MAX_TRANSFER_BYTES,
};
use rmm_protocol::ids::TransferId;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tokio::sync::mpsc;

use crate::platform::CloseOrigin;

/// Entrées lues au plus dans un répertoire avant tri (les suivantes sont ignorées et la liste est
/// marquée tronquée) : borne la mémoire face à un répertoire démesuré.
const MAX_SCANNED_ENTRIES: usize = 100_000;
/// Âge au-delà duquel un fichier temporaire abandonné est supprimé au transfert suivant dans le même
/// répertoire.
const STALE_PART_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Entrées examinées au plus pour ce ménage.
const MAX_SWEPT_ENTRIES: usize = 10_000;
/// Taille du tampon de relecture (empreinte d'un début de fichier à la reprise).
const REHASH_BUFFER: usize = 1024 * 1024;
const PART_PREFIX: &str = ".rmm-";
const PART_SUFFIX: &str = ".part";

/// Transferts en cours dans ce processus : un même transfert ne tourne jamais deux fois à la fois
/// (deux écritures dans le même fichier temporaire le corrompraient).
static ACTIVE: LazyLock<Mutex<HashSet<TransferId>>> = LazyLock::new(Mutex::default);

/// Réservation d'un identifiant de transfert, rendue à la destruction.
#[derive(Debug)]
pub(crate) struct ActiveGuard(TransferId);

impl ActiveGuard {
    pub(crate) fn acquire(transfer_id: TransferId) -> Result<Self, FilesError> {
        let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
        if active.insert(transfer_id) {
            Ok(Self(transfer_id))
        } else {
            Err(FilesError::new(
                FilesErrorCode::Busy,
                "ce transfert est déjà en cours",
            ))
        }
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        ACTIVE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

pub(crate) fn path_error(error: PathError) -> FilesError {
    FilesError::new(FilesErrorCode::InvalidPath, error.to_string())
}

/// Traduit une erreur du système. Les erreurs de `std::fs` ne contiennent pas le chemin.
pub(crate) fn io_error(what: &str, error: &io::Error) -> FilesError {
    let code = match error.kind() {
        io::ErrorKind::NotFound => FilesErrorCode::NotFound,
        io::ErrorKind::PermissionDenied => FilesErrorCode::AccessDenied,
        io::ErrorKind::AlreadyExists => FilesErrorCode::AlreadyExists,
        io::ErrorKind::DirectoryNotEmpty => FilesErrorCode::NotEmpty,
        io::ErrorKind::NotADirectory => FilesErrorCode::NotADirectory,
        io::ErrorKind::IsADirectory => FilesErrorCode::NotAFile,
        io::ErrorKind::FileTooLarge => FilesErrorCode::TooLarge,
        _ => FilesErrorCode::Io,
    };
    FilesError::new(code, format!("{what} : {error}"))
}

/// Chemin canonique d'un chemin existant, sous sa forme affichable.
fn canonical(flavor: PathFlavor, lexical: &str) -> Result<(PathBuf, String), FilesError> {
    let resolved = fs::canonicalize(lexical).map_err(|error| io_error("chemin", &error))?;
    let raw = resolved.to_str().ok_or_else(|| {
        FilesError::new(
            FilesErrorCode::InvalidPath,
            "chemin canonique non représentable",
        )
    })?;
    let display = flavor.from_canonical(raw).map_err(path_error)?;
    Ok((PathBuf::from(&display), display))
}

/// Comme [`canonical`], mais refuse un chemin qui n'est pas déjà sous sa forme canonique.
fn resolve_exact(flavor: PathFlavor, lexical: &str) -> Result<(PathBuf, String), FilesError> {
    let (path, display) = canonical(flavor, lexical)?;
    if flavor.same(&display, lexical) {
        Ok((path, display))
    } else {
        Err(FilesError::redirected(display))
    }
}

/// Répertoire parent canonique et nom d'un chemin absolu valide (jamais une racine).
fn parent_and_name(
    flavor: PathFlavor,
    lexical: &str,
) -> Result<(PathBuf, String, String), FilesError> {
    flavor.check_absolute(lexical).map_err(path_error)?;
    let (parent, name) = flavor.split(lexical).ok_or_else(|| {
        FilesError::new(
            FilesErrorCode::InvalidPath,
            "opération impossible sur une racine",
        )
    })?;
    let (dir, dir_display) = resolve_exact(flavor, parent)?;
    let name = name.to_owned();
    Ok((dir, dir_display, name))
}

fn is_link(metadata: &fs::Metadata) -> bool {
    // Sous Windows, `is_symlink` couvre les liens symboliques, les jonctions et les points de
    // montage (points d'analyse « substituts de nom ») ; les autres points d'analyse (fichiers
    // OneDrive à la demande, déduplication) ne redirigent pas un nom et restent admis.
    metadata.file_type().is_symlink()
}

fn kind_of(file_type: fs::FileType) -> EntryKind {
    if file_type.is_symlink() {
        EntryKind::Link
    } else if file_type.is_dir() {
        EntryKind::Directory
    } else if file_type.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    }
}

/// Longueur d'une chaîne une fois échappée en JSON (pour le budget de la liste).
fn json_len(text: &str) -> usize {
    text.chars()
        .map(|c| match c {
            '"' | '\\' => 2,
            c if c < ' ' => 6,
            c => c.len_utf8(),
        })
        .sum()
}

/// Liste un répertoire, ou les racines du système sans chemin.
pub(crate) fn list(flavor: PathFlavor, path: Option<&str>) -> Result<DirectoryListing, FilesError> {
    let Some(lexical) = path else {
        return Ok(DirectoryListing {
            path: None,
            parent: None,
            entries: roots(flavor),
            truncated: false,
            skipped: 0,
        });
    };
    flavor.check_absolute(lexical).map_err(path_error)?;
    let (dir, display) = canonical(flavor, lexical)?;
    let metadata = fs::metadata(&dir).map_err(|error| io_error("répertoire", &error))?;
    if !metadata.is_dir() {
        return Err(FilesError::new(
            FilesErrorCode::NotADirectory,
            "ce chemin n'est pas un répertoire",
        ));
    }
    let reader = fs::read_dir(&dir).map_err(|error| io_error("répertoire", &error))?;
    let mut entries = Vec::new();
    let mut skipped = 0u32;
    let mut truncated = false;
    for entry in reader {
        if entries.len() >= MAX_SCANNED_ENTRIES {
            truncated = true;
            break;
        }
        let Ok(entry) = entry else {
            skipped = skipped.saturating_add(1);
            continue;
        };
        let Ok(name) = entry.file_name().into_string() else {
            skipped = skipped.saturating_add(1);
            continue;
        };
        let (kind, size, modified) = match entry.file_type() {
            Ok(file_type) => {
                let kind = kind_of(file_type);
                // Sans suivre les liens : `DirEntry::metadata` ne les suit pas.
                let metadata = entry.metadata().ok();
                let size = metadata
                    .as_ref()
                    .filter(|_| kind == EntryKind::File)
                    .map(fs::Metadata::len);
                let modified = metadata
                    .and_then(|metadata| metadata.modified().ok())
                    .map(OffsetDateTime::from);
                (kind, size, modified)
            }
            Err(_) => (EntryKind::Other, None, None),
        };
        let path = flavor.join(&display, &name);
        entries.push(FileEntry {
            name,
            path,
            kind,
            size,
            modified,
        });
    }
    entries.sort_by(|left, right| {
        let rank = |entry: &FileEntry| u8::from(entry.kind != EntryKind::Directory);
        rank(left)
            .cmp(&rank(right))
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.name.cmp(&right.name))
    });
    let mut budget = MAX_LISTING_TEXT_BYTES;
    let mut kept = 0;
    for entry in &entries {
        let cost = json_len(&entry.name) + json_len(&entry.path);
        if kept >= MAX_LISTING_ENTRIES || cost > budget {
            truncated = true;
            break;
        }
        budget -= cost;
        kept += 1;
    }
    entries.truncate(kept);
    let parent = flavor.split(&display).map(|(parent, _)| parent.to_owned());
    Ok(DirectoryListing {
        path: Some(display),
        parent,
        entries,
        truncated,
        skipped,
    })
}

/// Racines : `/` sous Unix, lecteurs présents sous Windows.
fn roots(flavor: PathFlavor) -> Vec<FileEntry> {
    let candidates: Vec<String> = match flavor {
        PathFlavor::Unix => vec!["/".to_owned()],
        PathFlavor::Windows => (b'A'..=b'Z')
            .map(|letter| format!("{}:\\", char::from(letter)))
            .collect(),
    };
    candidates
        .into_iter()
        .filter(|root| fs::metadata(root).is_ok_and(|metadata| metadata.is_dir()))
        .map(|root| FileEntry {
            name: root.trim_end_matches('\\').to_owned(),
            path: root,
            kind: EntryKind::Directory,
            size: None,
            modified: None,
        })
        .collect()
}

/// Crée un répertoire (pas de création en cascade).
pub(crate) fn create_directory(flavor: PathFlavor, lexical: &str) -> Result<String, FilesError> {
    let (dir, dir_display, name) = parent_and_name(flavor, lexical)?;
    fs::create_dir(dir.join(&name)).map_err(|error| io_error("création", &error))?;
    Ok(flavor.join(&dir_display, &name))
}

/// Supprime un fichier ou un répertoire vide ; jamais un lien, jamais récursivement.
pub(crate) fn delete(flavor: PathFlavor, lexical: &str) -> Result<String, FilesError> {
    let (dir, dir_display, name) = parent_and_name(flavor, lexical)?;
    let target = dir.join(&name);
    let metadata = fs::symlink_metadata(&target).map_err(|error| io_error("cible", &error))?;
    if is_link(&metadata) {
        return Err(FilesError::new(
            FilesErrorCode::IsLink,
            "la cible est un lien : suppression refusée",
        ));
    }
    if metadata.is_dir() {
        fs::remove_dir(&target).map_err(|error| io_error("suppression", &error))?;
    } else if metadata.is_file() {
        fs::remove_file(&target).map_err(|error| io_error("suppression", &error))?;
    } else {
        return Err(FilesError::new(
            FilesErrorCode::NotAFile,
            "ni fichier ni répertoire : suppression refusée",
        ));
    }
    Ok(flavor.join(&dir_display, &name))
}

/// Ouvre un fichier existant en lecture et écriture, sans suivre un lien final.
fn open_existing(path: &Path, write: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(write);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options.open(path)
}

/// Crée un fichier temporaire neuf, en exclusivité (jamais à travers un lien), privé sous Unix.
fn create_part(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Empreinte des `len` premiers octets de `file`, laissé positionné à `len`.
fn hash_prefix(file: &mut File, len: u64) -> io::Result<Sha256> {
    let mut hasher = Sha256::new();
    file.seek(SeekFrom::Start(0))?;
    let mut remaining = len;
    let mut buffer = vec![0u8; REHASH_BUFFER];
    while remaining > 0 {
        let want = usize::try_from(remaining.min(REHASH_BUFFER as u64)).unwrap_or(REHASH_BUFFER);
        let read = file.read(&mut buffer[..want])?;
        if read == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        hasher.update(&buffer[..read]);
        remaining -= read as u64;
    }
    Ok(hasher)
}

fn part_name(transfer_id: TransferId) -> String {
    format!("{PART_PREFIX}{transfer_id}{PART_SUFFIX}")
}

/// Supprime les fichiers temporaires abandonnés depuis plus de [`STALE_PART_AGE`] dans `dir`.
fn sweep_stale_parts(dir: &Path) {
    let Ok(reader) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in reader.take(MAX_SWEPT_ENTRIES).flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !(name.starts_with(PART_PREFIX) && name.ends_with(PART_SUFFIX)) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let stale = metadata.is_file()
            && !is_link(&metadata)
            && metadata
                .modified()
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > STALE_PART_AGE);
        if stale {
            match fs::remove_file(entry.path()) {
                Ok(()) => tracing::info!(name, "fichier temporaire abandonné supprimé"),
                Err(error) => tracing::debug!(name, %error, "fichier temporaire non supprimé"),
            }
        }
    }
}

pub(crate) fn remove_part(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "fichier temporaire non supprimé"),
    }
}

/// Vérifie que l'emplacement cible peut recevoir le fichier.
fn check_target(target: &Path, overwrite: bool) -> Result<(), FilesError> {
    match fs::symlink_metadata(target) {
        Ok(metadata) if is_link(&metadata) => Err(FilesError::new(
            FilesErrorCode::IsLink,
            "la cible est un lien : écriture refusée",
        )),
        Ok(metadata) if !metadata.is_file() => Err(FilesError::new(
            FilesErrorCode::NotAFile,
            "la cible existe et n'est pas un fichier",
        )),
        Ok(_) if !overwrite => Err(FilesError::new(
            FilesErrorCode::AlreadyExists,
            "un fichier existe déjà à cet emplacement",
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error("cible", &error)),
    }
}

/// Réception d'un fichier vers le poste, dans son fichier temporaire.
pub(crate) struct Upload {
    file: File,
    hasher: Sha256,
    received: u64,
    expected: FileDigest,
    overwrite: bool,
    flavor: PathFlavor,
    dir: PathBuf,
    dir_display: String,
    name: String,
    part: PathBuf,
    _guard: ActiveGuard,
}

impl Upload {
    /// Prépare la réception : vérifie la cible, puis crée le fichier temporaire ou reprend celui
    /// d'une tentative précédente (au plus à `order.resume_from`), s'il passe le contrôle de
    /// `open_kept` ; son début est alors re-haché.
    pub(crate) fn prepare(
        flavor: PathFlavor,
        order: &FileTransfer,
        open_kept: OpenKept,
    ) -> Result<Self, FilesError> {
        let expected = order.expected.ok_or_else(|| {
            FilesError::new(
                FilesErrorCode::Protocol,
                "taille et empreinte attendues absentes",
            )
        })?;
        if expected.size > MAX_TRANSFER_BYTES {
            return Err(FilesError::new(
                FilesErrorCode::TooLarge,
                format!("fichier au-delà du plafond de {MAX_TRANSFER_BYTES} octets"),
            ));
        }
        let (dir, dir_display, name) = parent_and_name(flavor, &order.remote_path)?;
        check_target(&dir.join(&name), order.overwrite)?;
        let guard = ActiveGuard::acquire(order.transfer_id)?;
        sweep_stale_parts(&dir);

        let part = dir.join(part_name(order.transfer_id));
        let (mut file, kept) = open_part(&part, order.resume_from.min(expected.size), open_kept)?;
        let hasher = match hash_prefix(&mut file, kept) {
            Ok(hasher) => hasher,
            Err(error) => {
                // Fermé d'abord : sous Windows, un temporaire repris ne se supprime pas ouvert.
                drop(file);
                remove_part(&part);
                return Err(io_error("relecture du fichier temporaire", &error));
            }
        };
        Ok(Self {
            file,
            hasher,
            received: kept,
            expected,
            overwrite: order.overwrite,
            flavor,
            dir,
            dir_display,
            name,
            part,
            _guard: guard,
        })
    }

    /// Chemin du fichier temporaire.
    pub(crate) fn part(&self) -> &Path {
        &self.part
    }

    /// Octets déjà reçus (le décalage de reprise annoncé au spectateur).
    pub(crate) fn received(&self) -> u64 {
        self.received
    }

    pub(crate) fn expected(&self) -> FileDigest {
        self.expected
    }

    /// Écrit un morceau à la suite.
    pub(crate) fn write(&mut self, bytes: &[u8]) -> Result<(), FilesError> {
        self.file
            .write_all(bytes)
            .map_err(|error| io_error("écriture", &error))?;
        self.hasher.update(bytes);
        self.received += bytes.len() as u64;
        Ok(())
    }

    /// Écrit les morceaux reçus jusqu'à la fermeture de `chunks` ou la première erreur.
    pub(crate) fn write_from(mut self, mut chunks: mpsc::Receiver<Vec<u8>>) -> WriteOutcome {
        while let Some(chunk) = chunks.blocking_recv() {
            if let Err(error) = self.write(&chunk) {
                return (self, Err(error));
            }
        }
        (self, Ok(()))
    }

    /// Vérifie taille et empreinte, puis met le fichier à sa place. Échec : le temporaire est
    /// supprimé et rien n'apparaît à l'emplacement cible. `origin` est relu juste avant la mise en
    /// place : la synchronisation peut durer, et l'utilisateur du poste mettre fin au transfert.
    pub(crate) fn commit(self, origin: &CloseOrigin) -> Result<(String, FileDigest), CommitError> {
        let Self {
            file,
            hasher,
            received,
            expected,
            overwrite,
            flavor,
            dir,
            dir_display,
            name,
            part,
            _guard,
        } = self;
        let sha256: [u8; 32] = hasher.finalize().into();
        let digest = FileDigest {
            size: received,
            sha256,
        };
        if digest != expected {
            drop(file);
            remove_part(&part);
            return Err(CommitError::Integrity);
        }
        let replaced = match seal(&file, &dir.join(&name), overwrite) {
            Ok(replaced) => replaced,
            Err(error) => {
                drop(file);
                remove_part(&part);
                return Err(CommitError::Failed(error));
            }
        };
        drop(file);
        if origin.by_user() {
            remove_part(&part);
            return Err(CommitError::EndedByUser);
        }
        match place(
            &part,
            &dir,
            &dir_display,
            &name,
            flavor,
            overwrite,
            &replaced,
        ) {
            Ok(()) => Ok((flavor.join(&dir_display, &name), digest)),
            Err(error) => {
                remove_part(&part);
                Err(CommitError::Failed(error))
            }
        }
    }

    /// Garde le fichier temporaire pour une reprise ; rend les octets gardés.
    pub(crate) fn keep(self) -> u64 {
        if let Err(error) = self.file.sync_data() {
            tracing::debug!(%error, "fichier temporaire non synchronisé");
        }
        if self.received == 0 {
            drop(self.file);
            remove_part(&self.part);
        }
        self.received
    }

    /// Abandonne la réception : le fichier temporaire est supprimé.
    pub(crate) fn discard(self) {
        drop(self.file);
        remove_part(&self.part);
    }
}

impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("received", &self.received)
            .field("expected_size", &self.expected.size)
            .finish_non_exhaustive()
    }
}

pub(crate) type WriteOutcome = (Upload, Result<(), FilesError>);

#[derive(Debug)]
pub(crate) enum CommitError {
    /// Taille ou empreinte différente de l'attendue.
    Integrity,
    /// L'utilisateur du poste a mis fin au transfert avant la mise en place.
    EndedByUser,
    Failed(FilesError),
}

/// Remet un temporaire repris en `0600` : un arrêt brutal entre la pose des droits finals et le
/// renommage a pu le laisser plus ouvert.
#[cfg(unix)]
fn make_private(file: &File) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn make_private(_file: &File) -> io::Result<()> {
    Ok(())
}

/// Rouvre le temporaire d'une tentative précédente, en lecture et écriture, sans suivre un lien.
/// `None` si ce n'est pas sûrement le fichier que l'agent y avait laissé : l'envoi repart alors
/// d'un temporaire neuf. Ne modifie jamais le fichier ouvert. Propre au système : `open_sole` sous
/// Unix, `rmm_agent_windows::files::open_sole` sous Windows.
pub type OpenKept = fn(&Path) -> io::Result<Option<File>>;

/// [`OpenKept`] sous Unix.
#[cfg(unix)]
pub fn open_sole(part: &Path) -> io::Result<Option<File>> {
    let file = open_existing(part, true)?;
    Ok(is_sole_name(&file, part)?.then_some(file))
}

/// `true` si `file` est un fichier ordinaire du compte du service, dont `part` est le seul nom.
///
/// Un lien physique vers un fichier d'autrui a au moins deux noms. Le nombre de liens du descripteur
/// ne suffit pas : `part` peut être retiré juste après l'ouverture. Il est donc relu **par le nom**,
/// avec l'identité : le même objet, joignable par `part`, n'a que ce nom.
///
/// Course résiduelle, très étroite (ADR 0008) : le nom retiré avant `fstat`, reposé, puis retiré de
/// nouveau pendant `lstat`, entre la résolution du nom et la lecture du nombre de liens.
#[cfg(unix)]
fn is_sole_name(file: &File, part: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;

    let opened = file.metadata()?;
    let named = fs::symlink_metadata(part)?;
    // SAFETY : `geteuid` n'a pas de précondition.
    let service = unsafe { libc::geteuid() };
    Ok(opened.is_file()
        && opened.nlink() == 1
        && named.nlink() == 1
        && (opened.dev(), opened.ino()) == (named.dev(), named.ino())
        && (opened.uid() == service || super::rights::ownership_ignored(file)))
}

/// Ouvre le fichier temporaire : neuf, ou repris et tronqué à `resume_from` au plus. Rend le
/// fichier et le nombre d'octets gardés.
fn open_part(
    part: &Path,
    resume_from: u64,
    open_kept: OpenKept,
) -> Result<(File, u64), FilesError> {
    let part_error = |error: io::Error| io_error("fichier temporaire", &error);
    let existing = match fs::symlink_metadata(part) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(part_error(error)),
    };
    if let Some(metadata) = existing {
        // Un lien ou un autre objet à la place du temporaire est écarté sans être ouvert.
        if resume_from > 0
            && metadata.is_file()
            && !is_link(&metadata)
            && let Some(file) = reopen_kept(part, open_kept).map_err(part_error)?
        {
            // Taille du fichier contrôlé, pas de celui vu avant l'ouverture.
            let kept = resume_from.min(file.metadata().map_err(part_error)?.len());
            file.set_len(kept).map_err(part_error)?;
            return Ok((file, kept));
        }
        match fs::remove_file(part) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(part_error(error)),
        }
    }
    let file = create_part(part).map_err(part_error)?;
    Ok((file, 0))
}

/// Temporaire d'une tentative précédente, contrôlé puis remis en privé ; `None` s'il faut repartir
/// d'un temporaire neuf.
fn reopen_kept(part: &Path, open_kept: OpenKept) -> io::Result<Option<File>> {
    let file = match open_kept(part) {
        Ok(Some(file)) => file,
        Ok(None) => {
            tracing::warn!(
                "fichier temporaire non repris : autre nom, autre compte ou fichier remplacé"
            );
            return Ok(None);
        }
        // Retiré depuis qu'on l'a vu.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    match make_private(&file) {
        Ok(()) => Ok(Some(file)),
        // Système de fichiers sans modes (FAT…) : un temporaire neuf reprend de zéro.
        Err(error) => {
            tracing::debug!(%error, "fichier temporaire non repris : mode privé refusé");
            Ok(None)
        }
    }
}

/// Droits du fichier remplacé (`None` : fichier neuf).
#[cfg(unix)]
type Replaced = Option<super::rights::Rights>;
/// Hors Unix, les droits sont ceux que le répertoire transmet : rien à reprendre.
#[cfg(not(unix))]
type Replaced = ();

/// Permissions finales et synchronisation sur disque du fichier vérifié : les droits du fichier
/// remplacé à `target`, ou `0644` pour un fichier neuf. Rend les droits repris, que [`place`]
/// revérifie.
#[cfg(unix)]
fn seal(file: &File, target: &Path, overwrite: bool) -> Result<Replaced, FilesError> {
    use std::os::unix::fs::PermissionsExt;
    let replaced = if overwrite {
        super::rights::Rights::of_target(target)?
    } else {
        None
    };
    match &replaced {
        Some(rights) => rights.apply(file)?,
        None => file
            .set_permissions(fs::Permissions::from_mode(0o644))
            .map_err(|error| io_error("permissions", &error))?,
    }
    sync(file)?;
    Ok(replaced)
}

#[cfg(not(unix))]
fn seal(file: &File, _target: &Path, _overwrite: bool) -> Result<Replaced, FilesError> {
    sync(file)
}

fn sync(file: &File) -> Result<(), FilesError> {
    file.sync_all()
        .map_err(|error| io_error("synchronisation", &error))
}

/// Refuse la mise en place si les droits de la cible ne sont plus ceux repris par [`seal`] (cible
/// restreinte, remplacée ou apparue pendant la synchronisation sur disque).
#[cfg(unix)]
fn check_replaced(target: &Path, replaced: &Replaced) -> Result<(), FilesError> {
    if super::rights::Rights::of_target(target)? == *replaced {
        Ok(())
    } else {
        Err(FilesError::new(
            FilesErrorCode::Changed,
            "la cible ou ses droits ont changé pendant le transfert",
        ))
    }
}

#[cfg(not(unix))]
fn check_replaced(_target: &Path, _replaced: &Replaced) -> Result<(), FilesError> {
    Ok(())
}

/// Renomme le fichier temporaire vérifié (et fermé) à sa place.
fn place(
    part: &Path,
    dir: &Path,
    dir_display: &str,
    name: &str,
    flavor: PathFlavor,
    overwrite: bool,
    replaced: &Replaced,
) -> Result<(), FilesError> {
    // Le répertoire n'a pas été remplacé par un lien depuis la préparation (réduit la fenêtre ;
    // voir ADR 0008 pour la course résiduelle).
    resolve_exact(flavor, dir_display)?;
    let target = dir.join(name);
    check_target(&target, overwrite)?;
    if overwrite {
        check_replaced(&target, replaced)?;
        fs::rename(part, &target).map_err(|error| io_error("mise en place", &error))?;
    } else {
        // Lien physique : échoue si la cible est apparue entre-temps, sans jamais l'écraser.
        match fs::hard_link(part, &target) {
            Ok(()) => remove_part(part),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(io_error("mise en place", &error));
            }
            Err(_) => {
                // Système de fichiers sans liens physiques (FAT, exFAT…) : vérification puis
                // renommage.
                check_target(&target, false)?;
                fs::rename(part, &target).map_err(|error| io_error("mise en place", &error))?;
            }
        }
    }
    if let Err(error) = crate::fsutil::sync_dir(dir) {
        tracing::debug!(%error, "répertoire cible non synchronisé");
    }
    Ok(())
}

/// Lecture d'un fichier du poste, pour l'envoyer.
pub(crate) struct Download {
    file: File,
    hasher: Sha256,
    size: u64,
    position: u64,
    path: String,
    _guard: ActiveGuard,
}

impl std::fmt::Debug for Download {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Download")
            .field("size", &self.size)
            .field("position", &self.position)
            .finish_non_exhaustive()
    }
}

impl Download {
    /// Ouvre le fichier et re-hache son début jusqu'au décalage de reprise.
    pub(crate) fn open(flavor: PathFlavor, order: &FileTransfer) -> Result<Self, FilesError> {
        let lexical = order.remote_path.as_str();
        flavor.check_absolute(lexical).map_err(path_error)?;
        let metadata =
            fs::symlink_metadata(lexical).map_err(|error| io_error("fichier", &error))?;
        if is_link(&metadata) {
            return Err(FilesError::new(
                FilesErrorCode::IsLink,
                "la cible est un lien : lecture refusée",
            ));
        }
        // Avant l'ouverture : ouvrir un tube nommé bloquerait.
        if !metadata.is_file() {
            return Err(FilesError::new(
                FilesErrorCode::NotAFile,
                "ce chemin n'est pas un fichier",
            ));
        }
        let (path, display) = resolve_exact(flavor, lexical)?;
        let guard = ActiveGuard::acquire(order.transfer_id)?;
        let mut file = open_existing(&path, false).map_err(|error| io_error("fichier", &error))?;
        let metadata = file
            .metadata()
            .map_err(|error| io_error("fichier", &error))?;
        if !metadata.is_file() {
            return Err(FilesError::new(
                FilesErrorCode::NotAFile,
                "ce chemin n'est pas un fichier",
            ));
        }
        let size = metadata.len();
        if size > MAX_TRANSFER_BYTES {
            return Err(FilesError::new(
                FilesErrorCode::TooLarge,
                format!("fichier au-delà du plafond de {MAX_TRANSFER_BYTES} octets"),
            ));
        }
        if order.resume_from > size {
            return Err(FilesError::new(
                FilesErrorCode::Changed,
                "décalage de reprise au-delà de la fin du fichier",
            ));
        }
        let hasher = hash_prefix(&mut file, order.resume_from)
            .map_err(|error| io_error("relecture", &error))?;
        Ok(Self {
            file,
            hasher,
            size,
            position: order.resume_from,
            path: display,
            _guard: guard,
        })
    }

    pub(crate) fn size(&self) -> u64 {
        self.size
    }

    pub(crate) fn position(&self) -> u64 {
        self.position
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    /// Morceau suivant (vide à la fin). Un fichier raccourci pendant la lecture donne `Changed`.
    pub(crate) fn next_chunk(&mut self) -> Result<Vec<u8>, FilesError> {
        let remaining = self.size - self.position;
        let want = usize::try_from(remaining.min(FILE_CHUNK_BYTES as u64)).unwrap_or(0);
        let mut chunk = vec![0u8; want];
        let mut filled = 0;
        while filled < want {
            let read = self
                .file
                .read(&mut chunk[filled..])
                .map_err(|error| io_error("lecture", &error))?;
            if read == 0 {
                return Err(FilesError::new(
                    FilesErrorCode::Changed,
                    "le fichier a raccourci pendant la lecture",
                ));
            }
            filled += read;
        }
        self.hasher.update(&chunk);
        self.position += want as u64;
        Ok(chunk)
    }

    /// Lit tout le reste dans `chunks` ; rend l'empreinte du fichier entier (sur la taille lue à
    /// l'ouverture). S'arrête si `chunks` est fermé (transfert interrompu).
    pub(crate) fn read_into(
        mut self,
        chunks: mpsc::Sender<Vec<u8>>,
    ) -> Result<FileDigest, FilesError> {
        while self.position < self.size {
            let chunk = self.next_chunk()?;
            if chunks.blocking_send(chunk).is_err() {
                return Err(FilesError::new(
                    FilesErrorCode::Cancelled,
                    "transfert interrompu",
                ));
            }
        }
        Ok(FileDigest {
            size: self.size,
            sha256: self.hasher.finalize().into(),
        })
    }
}

/// Cas d'échec de l'écrasement, qui demandent d'intervenir entre deux étapes de la mise en place.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

    use rmm_protocol::command::ExecContext;
    use rmm_protocol::files::TransferDirection;
    use rmm_protocol::ids::SessionId;
    use rmm_protocol::relay::{ChannelKind, RelayOpen};

    use super::*;

    const NEW: &[u8] = b"nouveau";

    /// Réception complète, prête à être validée, par-dessus une cible en `0600`.
    fn received() -> (tempfile::TempDir, PathBuf, Upload) {
        let (guard, target, order) = overwriting();
        let mut upload = Upload::prepare(PathFlavor::Unix, &order, open_sole).expect("préparation");
        upload.write(NEW).expect("écriture");
        (guard, target, upload)
    }

    /// Ordre d'écrasement d'une cible en `0600`.
    fn overwriting() -> (tempfile::TempDir, PathBuf, FileTransfer) {
        let guard = tempfile::tempdir().expect("répertoire temporaire");
        let dir = fs::canonicalize(guard.path()).expect("canonique");
        let target = dir.join("secret.conf");
        fs::write(&target, b"ancien").expect("cible");
        restrict(&target, 0o600);
        let order = FileTransfer {
            transfer_id: TransferId::new_random(),
            direction: TransferDirection::ToAgent,
            remote_path: target.to_str().expect("UTF-8").to_owned(),
            expected: Some(FileDigest {
                size: NEW.len() as u64,
                sha256: Sha256::digest(NEW).into(),
            }),
            resume_from: 0,
            overwrite: true,
            context: ExecContext::System,
            relay: RelayOpen {
                session_id: SessionId::new_random(),
                kind: ChannelKind::Files,
                url: "/relay".into(),
                token: "jeton".into(),
            },
            operator_name: String::new(),
        };
        (guard, target, order)
    }

    #[test]
    fn un_temporaire_repris_redevient_prive() {
        let (_guard, target, mut order) = overwriting();
        let mut upload = Upload::prepare(PathFlavor::Unix, &order, open_sole).expect("préparation");
        upload.write(&NEW[..3]).expect("écriture");
        let part = upload.part.clone();
        assert_eq!(upload.keep(), 3);
        // Arrêt brutal juste après la pose des droits finals.
        restrict(&part, 0o644);

        order.resume_from = 3;
        let mut upload = Upload::prepare(PathFlavor::Unix, &order, open_sole).expect("reprise");
        assert_eq!(upload.received(), 3, "début gardé");
        assert_eq!(mode(&part), 0o600);
        upload.write(&NEW[3..]).expect("écriture");
        upload
            .commit(&CloseOrigin::default())
            .expect("mise en place");
        assert_eq!(fs::read(&target).expect("cible"), NEW);
        assert_eq!(mode(&target), 0o600);
    }

    /// Envoi interrompu après 3 octets : l'ordre de reprise, et le temporaire gardé.
    fn interrupted() -> (tempfile::TempDir, PathBuf, FileTransfer) {
        let (guard, _target, mut order) = overwriting();
        let mut upload = Upload::prepare(PathFlavor::Unix, &order, open_sole).expect("préparation");
        upload.write(&NEW[..3]).expect("écriture");
        let part = upload.part.clone();
        assert_eq!(upload.keep(), 3);
        order.resume_from = 3;
        (guard, part, order)
    }

    /// Issue #11 : l'utilisateur du poste met à la place du temporaire un lien physique vers un
    /// fichier du service. Ni contenu, ni taille, ni mode de ce fichier ne bougent, et l'envoi
    /// repart de zéro dans un temporaire neuf.
    #[test]
    fn un_temporaire_remplace_par_un_lien_physique_n_est_pas_repris() {
        let (guard, part, order) = interrupted();
        let victim = guard.path().join("victime");
        fs::write(&victim, b"contenu du systeme").expect("victime");
        restrict(&victim, 0o644);
        fs::remove_file(&part).expect("retrait du temporaire");
        fs::hard_link(&victim, &part).expect("lien physique");

        let mut upload = Upload::prepare(PathFlavor::Unix, &order, open_sole).expect("reprise");
        assert_eq!(upload.received(), 0, "reprise de zéro");
        upload.write(NEW).expect("écriture");
        upload
            .commit(&CloseOrigin::default())
            .expect("mise en place");

        assert_eq!(fs::read(&victim).expect("victime"), b"contenu du systeme");
        assert_eq!(mode(&victim), 0o644);
        assert_eq!(fs::read(&order.remote_path).expect("cible"), NEW);
    }

    /// Le nom est retiré ou remplacé entre l'ouverture et le contrôle : le fichier ouvert n'a plus
    /// qu'un lien, mais ce n'est plus celui que désigne le nom du temporaire.
    #[test]
    fn un_fichier_ouvert_qui_n_est_plus_celui_du_nom_est_refuse() {
        let guard = tempfile::tempdir().expect("répertoire temporaire");
        let part = guard.path().join("part");
        let other = guard.path().join("autre");
        fs::write(&part, b"ouvert").expect("temporaire");
        let file = open_existing(&part, true).expect("ouverture");
        assert!(is_sole_name(&file, &part).expect("contrôle"));

        fs::hard_link(&part, &other).expect("lien physique");
        assert!(!is_sole_name(&file, &part).expect("contrôle"), "deux noms");

        fs::remove_file(&part).expect("retrait");
        fs::write(&part, b"remplacant").expect("remplaçant");
        assert!(
            !is_sole_name(&file, &part).expect("contrôle"),
            "autre objet"
        );
    }

    /// Un fichier d'un autre compte n'est pas repris : il en resterait propriétaire après l'envoi.
    #[test]
    fn un_temporaire_d_un_autre_compte_n_est_pas_repris() {
        let (_guard, part, order) = interrupted();
        let owner = fs::metadata(&part).expect("temporaire").uid();
        if std::os::unix::fs::chown(&part, Some(owner + 1), None).is_err() {
            // Sans privilège, le changement de propriétaire est refusé : cas joué sous root seulement.
            return;
        }
        let upload = Upload::prepare(PathFlavor::Unix, &order, open_sole).expect("reprise");
        assert_eq!(upload.received(), 0, "reprise de zéro");
        assert_eq!(fs::metadata(&part).expect("temporaire").uid(), owner);
    }

    fn restrict(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode");
    }

    fn mode(path: &Path) -> u32 {
        let metadata = fs::symlink_metadata(path).expect("métadonnées");
        metadata.permissions().mode() & 0o7777
    }

    #[test]
    fn des_droits_impossibles_a_reposer_laissent_la_cible_intacte() {
        let (_guard, target, mut upload) = received();
        // Un descripteur `O_PATH` refuse `fchown` et `fchmod` (EBADF), même à root.
        upload.file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH)
            .open(&upload.part)
            .expect("descripteur sans droits");
        let part = upload.part.clone();

        match upload.commit(&CloseOrigin::default()) {
            Err(CommitError::Failed(error)) => {
                assert!(error.message.contains("non conservés"), "{error}");
            }
            other => panic!("échec attendu : {other:?}"),
        }
        assert_eq!(fs::read(&target).expect("cible"), b"ancien");
        assert_eq!(mode(&target), 0o600);
        assert!(!part.exists(), "temporaire supprimé");
    }

    #[test]
    fn une_fin_par_l_utilisateur_laisse_la_cible_et_ses_droits() {
        let (_guard, target, upload) = received();
        let part = upload.part.clone();
        let origin = CloseOrigin::default();
        origin.set_by_user();

        assert!(matches!(
            upload.commit(&origin),
            Err(CommitError::EndedByUser)
        ));
        assert_eq!(fs::read(&target).expect("cible"), b"ancien");
        assert_eq!(mode(&target), 0o600);
        assert!(!part.exists(), "temporaire supprimé");
    }

    #[test]
    fn une_cible_restreinte_entre_temps_n_est_pas_remplacee() {
        let (_guard, target, upload) = received();
        restrict(&target, 0o644);
        let replaced = seal(&upload.file, &target, true).expect("droits repris");
        assert_eq!(mode(&upload.part), 0o644);
        restrict(&target, 0o600);

        let error = place(
            &upload.part,
            &upload.dir,
            &upload.dir_display,
            &upload.name,
            upload.flavor,
            true,
            &replaced,
        )
        .expect_err("refus attendu");
        assert_eq!(error.code, FilesErrorCode::Changed);
        assert_eq!(fs::read(&target).expect("cible"), b"ancien");
        assert_eq!(mode(&target), 0o600);
    }

    #[test]
    fn un_lien_pose_entre_temps_n_est_pas_suivi() {
        let (_guard, target, upload) = received();
        let other = upload.dir.join("autre");
        fs::rename(&target, &other).expect("déplacement");
        std::os::unix::fs::symlink(&other, &target).expect("lien");

        match upload.commit(&CloseOrigin::default()) {
            Err(CommitError::Failed(error)) => assert_eq!(error.code, FilesErrorCode::IsLink),
            other => panic!("échec attendu : {other:?}"),
        }
        assert_eq!(fs::read(&other).expect("autre"), b"ancien");
    }
}
