//! Téléchargement d'un [`Artifact`] dans le répertoire de travail, avec reprise, puis vérification
//! de sa taille et de son empreinte **avant toute exécution** (CDC §4.3 mécanisme 8).
//!
//! Le transport est un trait ([`Transport`]) : ce crate reste en Rust pur, sans client HTTP ni TLS.
//! La colle (`agent-windows-host`) le remplit avec le téléchargement épinglé de `rmm-agent`
//! (`rmm_agent::download`), qui réutilise le certificat épinglé du canal de contrôle ; les tests le
//! remplacent par un faux serveur en mémoire.
//!
//! Reprise : la longueur du fichier déjà présent est le décalage demandé au transport
//! (`Range: bytes=N-`). Une coupure en cours de route relance la demande à partir de ce qui a été
//! reçu, jusqu'à [`MAX_ATTEMPTS`] échecs **sans progrès**. Un serveur qui ignore la plage renvoie
//! tout le fichier : il est alors réécrit depuis le début. Jamais plus de `artifact.size` octets ne
//! sont écrits.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rmm_protocol::package::Artifact;
use sha2::{Digest, Sha256};

use crate::exec::CancelFlag;

/// Échecs consécutifs sans progrès tolérés avant d'abandonner.
pub const MAX_ATTEMPTS: u32 = 5;
/// Attente avant une nouvelle demande, multipliée par le rang de l'échec.
const RETRY_DELAY: Duration = Duration::from_secs(2);
/// Pas de l'attente (annulation et délai sont vus au plus tard après ce pas).
const POLL: Duration = Duration::from_millis(100);
/// Taille des lectures et écritures.
const CHUNK: usize = 64 * 1024;

/// Réponse ouverte par un transport.
pub struct Opened {
    /// Position, dans le fichier, du premier octet de `body` : le décalage demandé si la plage a été
    /// honorée, `0` si le serveur renvoie tout le fichier.
    pub start: u64,
    /// Corps de la réponse. Une erreur de lecture est une coupure (le téléchargement reprendra) ;
    /// une fin de flux avant la taille attendue aussi.
    pub body: Box<dyn Read>,
}

/// Source des octets d'un artefact.
pub trait Transport {
    /// Demande `url` à partir de l'octet `offset`. L'erreur est un message lisible, sans l'URL.
    fn open(&mut self, url: &str, offset: u64) -> Result<Opened, String>;
}

/// Échec d'un téléchargement.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// Le serveur envoie plus d'octets que la taille annoncée : rien n'est exécuté.
    #[error("le serveur envoie plus de {expected} octets (taille annoncée)")]
    TooLarge { expected: u64 },
    #[error("délai dépassé pendant le téléchargement")]
    TimedOut,
    #[error("téléchargement interrompu par une annulation ou l'arrêt de l'agent")]
    Cancelled,
    #[error("téléchargement impossible : {0}")]
    Transport(String),
    #[error("écriture du fichier téléchargé impossible : {0}")]
    Io(#[from] io::Error),
}

/// Le fichier ne correspond pas à l'artefact annoncé : rien n'est exécuté.
#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("taille {actual} octets au lieu de {expected}")]
    Size { actual: u64, expected: u64 },
    #[error("empreinte SHA-256 différente de celle annoncée")]
    Digest,
    #[error("lecture du fichier téléchargé impossible : {0}")]
    Io(#[from] io::Error),
}

impl VerifyError {
    /// Vrai si le fichier est lisible mais n'est pas celui annoncé (`IntegrityError`).
    pub fn is_mismatch(&self) -> bool {
        matches!(self, Self::Size { .. } | Self::Digest)
    }
}

/// Fichier vérifié. Sous Windows, il reste ouvert **sans partage en écriture** tant que cette
/// valeur vit : personne ne peut le modifier entre la vérification et la fin de l'installation.
#[derive(Debug)]
pub struct VerifiedFile {
    path: PathBuf,
    _guard: File,
}

impl VerifiedFile {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Télécharge `artifact` dans `file` (créé ou complété) jusqu'à sa taille annoncée.
pub fn fetch(
    artifact: &Artifact,
    file: &Path,
    transport: &mut dyn Transport,
    deadline: Instant,
    cancel: &CancelFlag,
) -> Result<(), FetchError> {
    fetch_with(artifact, file, transport, deadline, cancel, RETRY_DELAY)
}

fn fetch_with(
    artifact: &Artifact,
    file: &Path,
    transport: &mut dyn Transport,
    deadline: Instant,
    cancel: &CancelFlag,
    retry_delay: Duration,
) -> Result<(), FetchError> {
    let mut failures = 0u32;
    let mut best = current_len(file)?;
    let mut last_error = None;
    loop {
        check(deadline, cancel)?;
        let mut have = current_len(file)?;
        if have > artifact.size {
            // Reste d'un essai antérieur plus grand que l'artefact : on repart de zéro.
            std::fs::remove_file(file)?;
            have = 0;
        }
        if have == artifact.size {
            return Ok(());
        }
        let received = transport
            .open(&artifact.url, have)
            .map_err(FetchError::Transport)
            .and_then(|opened| receive(opened, have, artifact.size, file, deadline, cancel));
        match received {
            Ok(()) => {}
            Err(FetchError::Transport(error)) => {
                check(deadline, cancel)?;
                last_error = Some(error);
            }
            Err(other) => return Err(other),
        }
        let now = current_len(file)?;
        if now == artifact.size {
            continue;
        }
        if now > best {
            best = now;
            failures = 0;
        } else {
            failures += 1;
        }
        if failures >= MAX_ATTEMPTS {
            return Err(FetchError::Transport(last_error.unwrap_or_else(|| {
                format!(
                    "réponse incomplète du serveur ({now} octets sur {})",
                    artifact.size
                )
            })));
        }
        tracing::info!(
            received = now,
            expected = artifact.size,
            failures,
            "téléchargement interrompu : reprise"
        );
        // Après un progrès, la reprise est immédiate ; après un échec, l'attente s'allonge.
        if failures > 0 {
            wait(retry_delay * failures, deadline, cancel)?;
        }
    }
}

/// Écrit le corps de `opened` dans `file`, à partir de `opened.start`.
fn receive(
    mut opened: Opened,
    have: u64,
    size: u64,
    file: &Path,
    deadline: Instant,
    cancel: &CancelFlag,
) -> Result<(), FetchError> {
    let mut out = if opened.start == 0 {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(file)?
    } else if opened.start == have {
        OpenOptions::new().append(true).open(file)?
    } else {
        return Err(FetchError::Transport(format!(
            "le serveur reprend à l'octet {} au lieu de {have}",
            opened.start
        )));
    };
    let mut position = opened.start;
    let mut buffer = vec![0u8; CHUNK];
    let result = loop {
        if let Err(error) = check(deadline, cancel) {
            break Err(error);
        }
        let read = match opened.body.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => break Err(FetchError::Transport(error.to_string())),
        };
        let end = position + read as u64;
        if end > size {
            break Err(FetchError::TooLarge { expected: size });
        }
        if let Err(error) = out.write_all(&buffer[..read]) {
            break Err(FetchError::Io(error));
        }
        position = end;
    };
    // Ce qui a été reçu reste sur disque pour la reprise, quelle que soit la fin.
    out.sync_all()?;
    result
}

/// Vérifie que `file` a la taille et l'empreinte de `artifact`. En cas de différence, le fichier est
/// supprimé et rien ne doit être exécuté.
pub fn verify(file: &Path, artifact: &Artifact) -> Result<VerifiedFile, VerifyError> {
    let result = check_file(file, artifact);
    if let Err(error) = &result
        && error.is_mismatch()
        && let Err(remove) = std::fs::remove_file(file)
    {
        tracing::warn!(%remove, "fichier non conforme non supprimé");
    }
    result
}

fn check_file(file: &Path, artifact: &Artifact) -> Result<VerifiedFile, VerifyError> {
    let mut guard = open_locked(file)?;
    let actual = guard.metadata()?.len();
    if actual != artifact.size {
        return Err(VerifyError::Size {
            actual,
            expected: artifact.size,
        });
    }
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    loop {
        let read = match guard.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(VerifyError::Io(error)),
        };
        hasher.update(&buffer[..read]);
    }
    if <[u8; 32]>::from(hasher.finalize()) != artifact.sha256 {
        return Err(VerifyError::Digest);
    }
    Ok(VerifiedFile {
        path: file.to_owned(),
        _guard: guard,
    })
}

/// Ouvre en lecture en refusant tout partage en écriture ou en suppression (Windows).
#[cfg(windows)]
fn open_locked(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    /// `FILE_SHARE_READ` : les autres ne peuvent que lire (et exécuter) le fichier.
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
}

#[cfg(not(windows))]
fn open_locked(path: &Path) -> io::Result<File> {
    File::open(path)
}

fn current_len(file: &Path) -> io::Result<u64> {
    match std::fs::metadata(file) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

fn check(deadline: Instant, cancel: &CancelFlag) -> Result<(), FetchError> {
    if cancel.is_cancelled() {
        return Err(FetchError::Cancelled);
    }
    if Instant::now() >= deadline {
        return Err(FetchError::TimedOut);
    }
    Ok(())
}

fn wait(delay: Duration, deadline: Instant, cancel: &CancelFlag) -> Result<(), FetchError> {
    let until = Instant::now() + delay;
    loop {
        check(deadline, cancel)?;
        let now = Instant::now();
        if now >= until {
            return Ok(());
        }
        std::thread::sleep(POLL.min(until - now));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::io::Cursor;

    pub(crate) fn artifact(content: &[u8]) -> Artifact {
        Artifact {
            url: "/packages/p1?jeton=secret".into(),
            size: content.len() as u64,
            sha256: Sha256::digest(content).into(),
        }
    }

    /// Réponse préparée d'un faux serveur.
    pub(crate) enum Reply {
        /// Honore la plage et envoie au plus `limit` octets, puis coupe (erreur de lecture).
        Range { limit: Option<usize> },
        /// Honore la plage, envoie `limit` octets, puis ne répond plus pendant `stall` à compter de la
        /// demande avant de couper : connexion bloquée. Avec `stall` égal au délai de l'ordre, ce délai
        /// est forcément échu à la coupure (il a commencé avant la demande), quelle que soit la
        /// vitesse de la machine.
        Stall { limit: usize, stall: Duration },
        /// Ignore la plage : tout le contenu depuis le début.
        Full,
        /// Refuse la demande.
        Refuse,
        /// Annonce une reprise à un autre octet que celui demandé.
        WrongStart,
    }

    /// Faux serveur : rejoue `replies` dans l'ordre et note les décalages demandés.
    pub(crate) struct FakeTransport {
        pub content: Vec<u8>,
        pub replies: VecDeque<Reply>,
        pub offsets: Vec<u64>,
    }

    impl FakeTransport {
        pub(crate) fn new(content: &[u8], replies: Vec<Reply>) -> Self {
            Self {
                content: content.to_vec(),
                replies: replies.into(),
                offsets: Vec::new(),
            }
        }
    }

    /// Corps qui rend ses octets puis une erreur de lecture (connexion coupée).
    struct Cut(Cursor<Vec<u8>>);

    impl Read for Cut {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            match self.0.read(buffer)? {
                0 => Err(io::Error::new(io::ErrorKind::ConnectionReset, "coupure")),
                read => Ok(read),
            }
        }
    }

    /// Corps qui rend ses octets, puis bloque jusqu'à `until` avant de couper.
    struct Stalled {
        body: Cut,
        until: Instant,
    }

    impl Read for Stalled {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.body.0.position() >= self.body.0.get_ref().len() as u64 {
                std::thread::sleep(self.until.saturating_duration_since(Instant::now()));
            }
            self.body.read(buffer)
        }
    }

    impl Transport for FakeTransport {
        fn open(&mut self, _url: &str, offset: u64) -> Result<Opened, String> {
            self.offsets.push(offset);
            let offset_usize = usize::try_from(offset).expect("décalage");
            match self
                .replies
                .pop_front()
                .unwrap_or(Reply::Range { limit: None })
            {
                Reply::Range { limit: None } => Ok(Opened {
                    start: offset,
                    body: Box::new(Cursor::new(self.content[offset_usize..].to_vec())),
                }),
                Reply::Range { limit: Some(limit) } => {
                    let end = (offset_usize + limit).min(self.content.len());
                    Ok(Opened {
                        start: offset,
                        body: Box::new(Cut(Cursor::new(self.content[offset_usize..end].to_vec()))),
                    })
                }
                Reply::Stall { limit, stall } => {
                    let end = (offset_usize + limit).min(self.content.len());
                    Ok(Opened {
                        start: offset,
                        body: Box::new(Stalled {
                            body: Cut(Cursor::new(self.content[offset_usize..end].to_vec())),
                            until: Instant::now() + stall,
                        }),
                    })
                }
                Reply::Full => Ok(Opened {
                    start: 0,
                    body: Box::new(Cursor::new(self.content.clone())),
                }),
                Reply::Refuse => Err("le serveur a répondu 503".into()),
                Reply::WrongStart => Ok(Opened {
                    start: offset + 1,
                    body: Box::new(Cursor::new(Vec::new())),
                }),
            }
        }
    }

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(600)
    }

    /// `fetch` sans attente entre les essais.
    fn fetch_now(
        artifact: &Artifact,
        file: &Path,
        transport: &mut FakeTransport,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<(), FetchError> {
        fetch_with(artifact, file, transport, deadline, cancel, Duration::ZERO)
    }

    fn content() -> Vec<u8> {
        (0..200_000u32).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn un_telechargement_coupe_reprend_a_l_octet_recu_puis_se_verifie() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.msi");
        let content = content();
        let artifact = artifact(&content);
        let mut transport = FakeTransport::new(
            &content,
            vec![
                Reply::Range {
                    limit: Some(70_000),
                },
                Reply::Range {
                    limit: Some(70_000),
                },
            ],
        );
        fetch_now(&artifact, &file, &mut transport, far(), &CancelFlag::new()).expect("téléchargé");
        assert_eq!(transport.offsets, vec![0, 70_000, 140_000]);
        let verified = verify(&file, &artifact).expect("conforme");
        assert_eq!(verified.path(), file);
        assert_eq!(std::fs::read(&file).expect("lecture"), content);
    }

    #[test]
    fn un_fichier_partiel_deja_present_est_complete_sans_tout_retelecharger() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.exe");
        let content = content();
        std::fs::write(&file, &content[..1234]).expect("partiel");
        let mut transport = FakeTransport::new(&content, vec![]);
        fetch_now(
            &artifact(&content),
            &file,
            &mut transport,
            far(),
            &CancelFlag::new(),
        )
        .expect("téléchargé");
        assert_eq!(transport.offsets, vec![1234]);
        assert_eq!(std::fs::read(&file).expect("lecture"), content);
    }

    #[test]
    fn un_serveur_qui_ignore_la_plage_fait_tout_reecrire() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.msi");
        let content = content();
        std::fs::write(&file, b"debut corrompu").expect("partiel");
        let mut transport = FakeTransport::new(&content, vec![Reply::Full]);
        fetch_now(
            &artifact(&content),
            &file,
            &mut transport,
            far(),
            &CancelFlag::new(),
        )
        .expect("téléchargé");
        assert_eq!(transport.offsets, vec![14]);
        assert_eq!(std::fs::read(&file).expect("lecture"), content);
    }

    #[test]
    fn un_serveur_qui_envoie_trop_est_refuse_sans_ecrire_au_dela() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.exe");
        let content = content();
        let mut short = artifact(&content);
        short.size = 100_000;
        let mut transport = FakeTransport::new(&content, vec![]);
        let error = fetch_now(&short, &file, &mut transport, far(), &CancelFlag::new())
            .expect_err("trop d'octets");
        assert!(matches!(error, FetchError::TooLarge { expected: 100_000 }));
        assert!(std::fs::metadata(&file).expect("fichier").len() <= 100_000);
    }

    #[test]
    fn des_echecs_sans_progres_finissent_par_abandonner() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.msi");
        let content = b"abc".to_vec();
        let replies = (0..MAX_ATTEMPTS + 1).map(|_| Reply::Refuse).collect();
        let mut transport = FakeTransport::new(&content, replies);
        let error = fetch_now(
            &artifact(&content),
            &file,
            &mut transport,
            far(),
            &CancelFlag::new(),
        )
        .expect_err("abandon");
        assert_eq!(transport.offsets.len(), MAX_ATTEMPTS as usize);
        assert!(error.to_string().contains("503"), "{error}");
        assert!(!error.to_string().contains("secret"));
    }

    #[test]
    fn l_attente_entre_deux_essais_s_arrete_a_l_echeance() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.msi");
        let content = b"abc".to_vec();
        let mut transport = FakeTransport::new(&content, vec![Reply::Refuse]);
        let deadline = Instant::now() + Duration::from_millis(300);
        let started = Instant::now();
        let error = fetch(
            &artifact(&content),
            &file,
            &mut transport,
            deadline,
            &CancelFlag::new(),
        )
        .expect_err("échéance");
        assert!(matches!(error, FetchError::TimedOut), "{error:?}");
        assert!(started.elapsed() < RETRY_DELAY);
    }

    #[test]
    fn une_reprise_au_mauvais_octet_est_une_coupure() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.msi");
        let content = content();
        std::fs::write(&file, &content[..10]).expect("partiel");
        let mut transport = FakeTransport::new(&content, vec![Reply::WrongStart]);
        fetch_now(
            &artifact(&content),
            &file,
            &mut transport,
            far(),
            &CancelFlag::new(),
        )
        .expect("téléchargé après reprise");
        assert_eq!(transport.offsets, vec![10, 10]);
        assert_eq!(std::fs::read(&file).expect("lecture"), content);
    }

    #[test]
    fn l_annulation_arrete_le_telechargement() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.msi");
        let content = content();
        let cancel = CancelFlag::new();
        cancel.cancel();
        let mut transport = FakeTransport::new(&content, vec![]);
        let error =
            fetch(&artifact(&content), &file, &mut transport, far(), &cancel).expect_err("annulé");
        assert!(matches!(error, FetchError::Cancelled));
        assert!(transport.offsets.is_empty());
    }

    #[test]
    fn un_fichier_de_mauvaise_taille_ou_empreinte_est_refuse_et_supprime() {
        let dir = tempfile::tempdir().expect("répertoire");
        let file = dir.path().join("package.msi");
        let content = b"contenu attendu".to_vec();

        std::fs::write(&file, b"contenu modifie").expect("écriture");
        let error = verify(&file, &artifact(&content)).expect_err("empreinte");
        assert!(matches!(error, VerifyError::Digest));
        assert!(error.is_mismatch());
        assert!(!file.exists(), "le fichier refusé est supprimé");

        std::fs::write(&file, b"court").expect("écriture");
        let error = verify(&file, &artifact(&content)).expect_err("taille");
        assert!(matches!(
            error,
            VerifyError::Size {
                actual: 5,
                expected: 15
            }
        ));
        assert!(!file.exists());

        let error = verify(&file, &artifact(&content)).expect_err("absent");
        assert!(!error.is_mismatch());
    }
}
