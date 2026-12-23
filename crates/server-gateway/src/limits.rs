//! Bornes du plan agent : ce qu'un pair, authentifié ou non, peut faire consommer au serveur.
//!
//! - **Textes reçus d'un agent** ([`clean_agent_info`], [`clean_inventory`], [`clean_message`]) :
//!   longueur bornée, caractères de contrôle retirés, listes plafonnées, avant toute écriture en
//!   base, tout audit et toute diffusion (#4, #94), pour toutes les variantes des messages (#116).
//!   Une trame ne pèse pas plus de 4 Mio, mais un nom d'hôte de 4 Mio recopié dans chaque liste de
//!   machines et chaque entrée d'audit, si.
//! - **Débit** ([`TokenBucket`]) : seau à jetons des messages et octets d'une session, et des
//!   entrées d'audit qu'elle provoque (#4, #5).
//! - **Répétitions** ([`RecentKeys`]) : un refus déjà constaté dans la fenêtre n'est ni réaudité
//!   ni recalculé (machine désactivée qui rejoue sa poignée de main, jeton d'enrôlement mort).
//! - **Octets lus avant l'admission** ([`Metered`]) : un pair non authentifié ne fait pas tamponner
//!   plus de [`PREAUTH_READ_BUDGET`] octets au serveur (#3).

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash};
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use rmm_protocol::command::CommandStatus;
use rmm_protocol::eventlog::{EventRecord, MAX_PAGE_SIZE};
use rmm_protocol::files::path::MAX_PATH_BYTES;
use rmm_protocol::files::{
    FilesError, FilesErrorCode, FilesResponse, MAX_LISTING_ENTRIES, TransferStatus,
};
use rmm_protocol::handshake::AgentInfo;
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentMessage, ChannelRefusal, Correlation};
use rmm_protocol::package::{InstallStatus, WindowsUpdate};
use rmm_protocol::update::UpdateState;
use rmm_server_core::repo::deployments::{MAX_LOG_TAIL_BYTES, MAX_UPDATE_IDS};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;

/// Nom d'hôte, domaine (RFC 1035 : 255 octets au plus).
pub(crate) const MAX_HOSTNAME_CHARS: usize = 255;
/// Version d'agent ou de paquet annoncée.
pub(crate) const MAX_VERSION_CHARS: usize = 64;
/// Champ descriptif du système ou du matériel (nom, version, build, modèle…).
pub(crate) const MAX_FIELD_CHARS: usize = 256;
/// Champ d'un logiciel installé (nom, version, éditeur, date).
pub(crate) const MAX_SOFTWARE_FIELD_CHARS: usize = 512;
/// Message lisible d'un agent (erreur, motif d'un refus ou d'un retour arrière).
pub(crate) const MAX_MESSAGE_CHARS: usize = 1024;
/// Disques, interfaces réseau, utilisateurs connectés retenus par inventaire.
pub(crate) const MAX_INVENTORY_ITEMS: usize = 256;
/// Adresses retenues par interface réseau.
pub(crate) const MAX_ADDRESSES_PER_INTERFACE: usize = 64;
/// Message formaté d'un événement de journal (plusieurs lignes).
pub(crate) const MAX_EVENT_MESSAGE_CHARS: usize = 64 * 1024;
/// Fin du journal d'un installeur : la base n'en garde que [`MAX_LOG_TAIL_BYTES`] octets.
pub(crate) const MAX_LOG_TAIL_CHARS: usize = MAX_LOG_TAIL_BYTES;

/// Octets qu'un pair peut faire lire au serveur avant d'être admis : TLS, en-tête HTTP, ouverture
/// WebSocket, `AgentHello` et `AgentAuth` en tiennent quelques kilo-octets.
pub(crate) const PREAUTH_READ_BUDGET: usize = 64 * 1024;
/// Valeur du budget qui veut dire « sans limite » (pair admis).
const UNLIMITED: usize = usize::MAX;

/// Texte reçu d'un agent : caractères de contrôle retirés, au plus `max_chars` caractères.
pub(crate) fn clean_text(text: &mut String, max_chars: usize) {
    let clean = !text.chars().any(char::is_control) && text.chars().nth(max_chars).is_none();
    if !clean {
        *text = text
            .chars()
            .filter(|c| !c.is_control())
            .take(max_chars)
            .collect();
    }
}

fn clean_option(text: &mut Option<String>, max_chars: usize) {
    if let Some(text) = text {
        clean_text(text, max_chars);
    }
}

/// Caractère de contrôle qu'un texte de plusieurs lignes ne garde pas (tout sauf `\n`, `\r`, `\t`).
fn is_stray_control(c: char) -> bool {
    c.is_control() && !matches!(c, '\n' | '\r' | '\t')
}

/// Texte de plusieurs lignes reçu d'un agent (journal, message d'événement) : sauts de ligne et
/// tabulations gardés, autres caractères de contrôle retirés, au plus `max_chars` caractères.
/// `keep_end` garde la fin (journal d'installeur : la cause d'un échec est à la fin), sinon le début.
fn clean_multiline(text: &mut String, max_chars: usize, keep_end: bool) {
    let stray = text.chars().any(is_stray_control);
    let count = text.chars().count();
    if !stray && count <= max_chars {
        return;
    }
    let kept = text.chars().filter(|c| !is_stray_control(*c));
    *text = if keep_end {
        let kept: Vec<char> = kept.collect();
        let start = kept.len().saturating_sub(max_chars);
        kept[start..].iter().collect()
    } else {
        kept.take(max_chars).collect()
    };
}

/// Identifiant ou chemin renvoyé tel quel au poste dans une demande suivante (chemin d'un fichier,
/// `UpdateID` d'un correctif) : jamais réécrit, puisqu'un chemin raccourci ou amputé d'un caractère
/// en désigne un autre. Rend `false` s'il est hors borne ; l'appelant l'écarte alors.
fn acceptable_reference(text: &str, max_bytes: usize) -> bool {
    text.len() <= max_bytes && !text.contains('\0')
}

fn clean_reason(status: &mut InstallStatus) {
    match status {
        InstallStatus::Failed { reason: text } | InstallStatus::Cancelled { detail: text } => {
            clean_text(text, MAX_MESSAGE_CHARS);
        }
        InstallStatus::Succeeded { .. }
        | InstallStatus::TimedOut
        | InstallStatus::IntegrityError => {}
    }
}

fn clean_event(record: &mut EventRecord) {
    clean_text(&mut record.log, MAX_FIELD_CHARS);
    clean_text(&mut record.provider, MAX_FIELD_CHARS);
    clean_text(&mut record.computer, MAX_HOSTNAME_CHARS);
    clean_option(&mut record.user_sid, MAX_FIELD_CHARS);
    clean_option(&mut record.task, MAX_FIELD_CHARS);
    clean_option(&mut record.keywords, MAX_FIELD_CHARS);
    if let Some(message) = &mut record.message {
        clean_multiline(message, MAX_EVENT_MESSAGE_CHARS, false);
    }
    // `raw_xml` reste tel quel : c'est le champ d'origine que garde l'export (lot 3, critère 4), et
    // un XML coupé n'est plus du XML. Il n'est ni enregistré ni audité : la page va à la console qui
    // l'a demandée, et sa taille est bornée par la trame (`MAX_CONTROL_FRAME_BYTES`).
}

/// Correctif annoncé : son `UpdateID` est renvoyé tel quel dans l'ordre d'installation.
fn clean_windows_update(update: &mut WindowsUpdate) -> bool {
    if !acceptable_reference(&update.update_id, MAX_FIELD_CHARS)
        || update.update_id.chars().any(char::is_control)
    {
        return false;
    }
    clean_text(&mut update.title, MAX_SOFTWARE_FIELD_CHARS);
    update.kb_article_ids.truncate(MAX_INVENTORY_ITEMS);
    for kb in &mut update.kb_article_ids {
        clean_text(kb, MAX_VERSION_CHARS);
    }
    clean_option(&mut update.classification, MAX_FIELD_CHARS);
    clean_option(&mut update.severity, MAX_FIELD_CHARS);
    true
}

/// Réponse hors bornes : un chemin qui ne peut pas être renvoyé tel quel au poste.
fn out_of_bounds_files_response() -> FilesResponse {
    FilesResponse::Failed(FilesError::new(
        FilesErrorCode::Protocol,
        "réponse de l'agent hors bornes",
    ))
}

fn clean_files_response(response: &mut FilesResponse) {
    let path_ok = |path: &str| acceptable_reference(path, MAX_PATH_BYTES);
    match response {
        FilesResponse::Listing(listing) => {
            let header_ok = listing.path.as_deref().is_none_or(path_ok)
                && listing.parent.as_deref().is_none_or(path_ok);
            if !header_ok {
                *response = out_of_bounds_files_response();
                return;
            }
            let before = listing.entries.len();
            listing
                .entries
                .retain(|entry| path_ok(&entry.name) && path_ok(&entry.path));
            if listing.entries.len() > MAX_LISTING_ENTRIES {
                listing.entries.truncate(MAX_LISTING_ENTRIES);
            }
            if listing.entries.len() < before {
                listing.truncated = true;
            }
        }
        FilesResponse::Created { path } | FilesResponse::Deleted { path } => {
            if !path_ok(path) {
                *response = out_of_bounds_files_response();
            }
        }
        FilesResponse::Failed(error) => {
            clean_text(&mut error.message, MAX_MESSAGE_CHARS);
            if error
                .canonical
                .as_deref()
                .is_some_and(|path| !path_ok(path))
            {
                error.canonical = None;
            }
        }
    }
}

/// Annonce de l'agent (`AgentAuth`), avant l'admission : ses champs vont au journal d'audit et,
/// à l'enrôlement, sur la machine.
pub(crate) fn clean_agent_info(info: &mut AgentInfo) {
    clean_text(&mut info.hostname, MAX_HOSTNAME_CHARS);
    clean_text(&mut info.agent_version, MAX_VERSION_CHARS);
    clean_text(&mut info.os_version, MAX_FIELD_CHARS);
    info.capabilities.truncate(MAX_INVENTORY_ITEMS);
}

/// Inventaire reçu, avant son enregistrement (machine, instantané, logiciels).
pub(crate) fn clean_inventory(inventory: &mut Inventory) {
    clean_text(&mut inventory.hostname, MAX_HOSTNAME_CHARS);
    clean_option(&mut inventory.domain, MAX_HOSTNAME_CHARS);
    clean_text(&mut inventory.os.name, MAX_FIELD_CHARS);
    clean_text(&mut inventory.os.version, MAX_FIELD_CHARS);
    clean_text(&mut inventory.os.build, MAX_FIELD_CHARS);
    if let Some(hardware) = &mut inventory.hardware {
        clean_option(&mut hardware.manufacturer, MAX_FIELD_CHARS);
        clean_option(&mut hardware.model, MAX_FIELD_CHARS);
        clean_option(&mut hardware.serial_number, MAX_FIELD_CHARS);
        clean_text(&mut hardware.cpu_model, MAX_FIELD_CHARS);
    }
    inventory.disks.truncate(MAX_INVENTORY_ITEMS);
    for disk in &mut inventory.disks {
        clean_text(&mut disk.mount_point, MAX_FIELD_CHARS);
        clean_option(&mut disk.file_system, MAX_FIELD_CHARS);
    }
    inventory.network.truncate(MAX_INVENTORY_ITEMS);
    for interface in &mut inventory.network {
        clean_text(&mut interface.name, MAX_FIELD_CHARS);
        clean_option(&mut interface.mac_address, MAX_FIELD_CHARS);
        interface.addresses.truncate(MAX_ADDRESSES_PER_INTERFACE);
    }
    inventory.logged_on_users.truncate(MAX_INVENTORY_ITEMS);
    for user in &mut inventory.logged_on_users {
        clean_text(user, MAX_FIELD_CHARS);
    }
    // Le nombre de logiciels est borné par la base (`MAX_SOFTWARE_PER_INVENTORY`), qui refuse
    // l'inventaire au-delà ; ici, la longueur de chaque champ.
    for software in &mut inventory.software {
        clean_text(&mut software.name, MAX_SOFTWARE_FIELD_CHARS);
        clean_option(&mut software.version, MAX_SOFTWARE_FIELD_CHARS);
        clean_option(&mut software.publisher, MAX_SOFTWARE_FIELD_CHARS);
        clean_option(&mut software.install_date, MAX_SOFTWARE_FIELD_CHARS);
    }
    if let Some(mobile) = &mut inventory.mobile {
        clean_option(&mut mobile.security_patch, MAX_FIELD_CHARS);
        clean_option(&mut mobile.network, MAX_FIELD_CHARS);
        clean_option(&mut mobile.device_name, MAX_FIELD_CHARS);
    }
}

/// Message d'agent, avant enregistrement, audit et diffusion : textes libres bornés (#4, #94, #116).
///
/// Le `match` est exhaustif, sans cas par défaut : une variante ajoutée au protocole ne compile pas
/// tant qu'elle n'est pas traitée ici. Trois sortes de textes :
/// - texte affiché, audité ou enregistré (motifs d'échec, messages d'erreur, champs descriptifs) :
///   [`clean_text`], une ligne, borne fixe ;
/// - journal ou message de plusieurs lignes : sauts de ligne gardés ([`clean_multiline`]) ;
/// - chemin ou identifiant renvoyé au poste : jamais réécrit, écarté s'il est hors borne.
///
/// Ne passent pas ici : la sortie des commandes (`CommandOutput`), bornée à l'écriture par le
/// plafond `max_output_bytes` de l'exécution, et le texte d'une demande d'aide (`HelpRequest`),
/// validé par `clean_help_message` qui l'écarte au lieu de le couper.
pub(crate) fn clean_message(message: &mut AgentMessage) {
    match message {
        AgentMessage::Inventory { inventory, .. } => clean_inventory(inventory),
        AgentMessage::Error { correlation, error } => {
            clean_text(&mut error.message, MAX_MESSAGE_CHARS);
            match correlation {
                Correlation::Update(version) => clean_text(version, MAX_VERSION_CHARS),
                Correlation::Request(_)
                | Correlation::Job(_)
                | Correlation::Deployment(_)
                | Correlation::Session(_)
                | Correlation::Transfer(_)
                | Correlation::None => {}
            }
        }
        AgentMessage::ChannelRefused { reason, .. } => match reason {
            ChannelRefusal::DisplayUnavailable { detail, .. }
            | ChannelRefusal::Failed { detail } => {
                clean_text(detail, MAX_MESSAGE_CHARS);
            }
            ChannelRefusal::ConsentDenied
            | ChannelRefusal::ConsentTimeout
            | ChannelRefusal::NoInteractiveSession
            | ChannelRefusal::WaylandSession
            | ChannelRefusal::Unsupported => {}
        },
        AgentMessage::UpdateStatus(status) => {
            clean_text(&mut status.version, MAX_VERSION_CHARS);
            match &mut status.state {
                UpdateState::Rejected { reason } => clean_text(reason, MAX_MESSAGE_CHARS),
                UpdateState::RolledBack {
                    failed_version,
                    reason,
                } => {
                    clean_text(failed_version, MAX_VERSION_CHARS);
                    clean_option(reason, MAX_MESSAGE_CHARS);
                }
                UpdateState::Downloading | UpdateState::Verified | UpdateState::AwaitingUser => {}
            }
        }
        // Motif d'échec enregistré (`command_results.failure_reason`), relu par chaque liste
        // d'exécutions et recopié dans le flux SSE.
        AgentMessage::CommandFinished(finished) => match &mut finished.status {
            CommandStatus::Failed { reason } => clean_text(reason, MAX_MESSAGE_CHARS),
            CommandStatus::Completed { .. }
            | CommandStatus::TimedOut
            | CommandStatus::Cancelled => {}
        },
        AgentMessage::EventLogPage { page, .. } => {
            page.records.truncate(MAX_PAGE_SIZE as usize);
            for record in &mut page.records {
                clean_event(record);
            }
        }
        // Le nombre de correctifs est borné par la base (`MAX_UPDATES_PER_MACHINE`), qui refuse le
        // relevé au-delà ; ici, chaque champ.
        AgentMessage::WindowsUpdates { updates, .. } => updates.retain_mut(clean_windows_update),
        AgentMessage::WindowsUpdatesInstalled(result) => {
            result.results.retain(|update| {
                acceptable_reference(&update.update_id, MAX_FIELD_CHARS)
                    && !update.update_id.chars().any(char::is_control)
            });
            result.results.truncate(MAX_UPDATE_IDS);
            for update in &mut result.results {
                clean_reason(&mut update.status);
            }
        }
        AgentMessage::PackageResult(result) => {
            clean_reason(&mut result.status);
            clean_multiline(&mut result.log_tail, MAX_LOG_TAIL_CHARS, true);
        }
        // Motif d'échec audité (`file.upload`, `file.download`).
        AgentMessage::FileTransferResult(result) => match &mut result.status {
            TransferStatus::Failed { reason, .. } => clean_text(reason, MAX_MESSAGE_CHARS),
            TransferStatus::Completed { .. }
            | TransferStatus::IntegrityError
            | TransferStatus::Interrupted { .. } => {}
        },
        // Message d'échec audité (`file.list`, `file.mkdir`, `file.delete`).
        AgentMessage::FilesResponse { response, .. } => clean_files_response(response),
        AgentMessage::CommandOutput(_)
        | AgentMessage::HelpRequest(_)
        | AgentMessage::Pong { .. }
        | AgentMessage::PackageProgress { .. }
        | AgentMessage::Unknown => {}
    }
}

/// Seau à jetons : `capacity` jetons au plus, `rate` jetons rendus par seconde. Une prise au-delà
/// de ce qui reste est acceptée à crédit : [`TokenBucket::take`] rend alors le temps qu'il faut
/// attendre pour rembourser la dette, que l'appelant passe sans rien lire.
#[derive(Debug, Clone)]
pub(crate) struct TokenBucket {
    capacity: f64,
    rate: f64,
    tokens: f64,
    last: Instant,
}

impl TokenBucket {
    pub(crate) fn new(capacity: f64, rate: f64, now: Instant) -> Self {
        Self {
            capacity,
            rate,
            tokens: capacity,
            last: now,
        }
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.rate).min(self.capacity);
        self.last = now;
    }

    /// Prend `amount` jetons, à crédit s'il le faut ; rend l'attente avant que le seau redevienne
    /// positif (zéro s'il l'est resté).
    pub(crate) fn take(&mut self, amount: f64, now: Instant) -> Duration {
        self.refill(now);
        self.tokens -= amount;
        if self.tokens >= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64(-self.tokens / self.rate)
        }
    }

    /// Prend `amount` jetons s'il en reste assez ; sinon ne prend rien et rend `false`.
    pub(crate) fn try_take(&mut self, amount: f64, now: Instant) -> bool {
        self.refill(now);
        if self.tokens >= amount {
            self.tokens -= amount;
            true
        } else {
            false
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Un verrou empoisonné ne protège qu'une table : on continue avec son contenu.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Clés vues récemment (dans `window`), au plus `capacity` : au-delà, les plus anciennes sortent.
/// Les clés sont hachées avec un sel propre au processus : un pair ne choisit pas les collisions.
#[derive(Debug)]
pub(crate) struct RecentKeys {
    seen: Mutex<HashMap<u64, Instant>>,
    hasher: RandomState,
    window: Duration,
    capacity: usize,
}

impl RecentKeys {
    pub(crate) fn new(window: Duration, capacity: usize) -> Self {
        Self {
            seen: Mutex::new(HashMap::new()),
            hasher: RandomState::new(),
            window,
            capacity: capacity.max(1),
        }
    }

    fn key(&self, key: &(impl Hash + ?Sized)) -> u64 {
        self.hasher.hash_one(key)
    }

    /// La clé a-t-elle été notée dans la fenêtre ?
    pub(crate) fn contains(&self, key: &(impl Hash + ?Sized), now: Instant) -> bool {
        let key = self.key(key);
        lock(&self.seen)
            .get(&key)
            .is_some_and(|at| now.saturating_duration_since(*at) < self.window)
    }

    /// Note la clé ; rend `true` si elle n'avait pas été notée dans la fenêtre (première fois).
    pub(crate) fn note(&self, key: &(impl Hash + ?Sized), now: Instant) -> bool {
        let key = self.key(key);
        let window = self.window;
        let mut seen = lock(&self.seen);
        if let Some(at) = seen.get(&key)
            && now.saturating_duration_since(*at) < window
        {
            return false;
        }
        if seen.len() >= self.capacity && !seen.contains_key(&key) {
            seen.retain(|_, at| now.saturating_duration_since(*at) < window);
            if seen.len() >= self.capacity
                && let Some(oldest) = seen.iter().min_by_key(|(_, at)| **at).map(|(k, _)| *k)
            {
                seen.remove(&oldest);
            }
        }
        seen.insert(key, now);
        true
    }
}

/// Budget d'octets lus d'une connexion, partagé entre le flux et la passerelle qui le lève à
/// l'admission ([`ReadBudget::lift`]).
#[derive(Debug, Clone)]
pub(crate) struct ReadBudget(Arc<AtomicUsize>);

impl ReadBudget {
    pub(crate) fn new(bytes: usize) -> Self {
        Self(Arc::new(AtomicUsize::new(bytes)))
    }

    /// Plus de limite : le pair est admis (ou confié à un service qui a ses propres bornes).
    pub(crate) fn lift(&self) {
        self.0.store(UNLIMITED, Ordering::Relaxed);
    }

    /// Réduit ce qui reste à lire à `bytes` au plus ; ne relève jamais le budget (#158).
    pub(crate) fn cap(&self, bytes: usize) {
        self.0.fetch_min(bytes, Ordering::Relaxed);
    }
}

/// Flux dont les lectures sont décomptées d'un [`ReadBudget`] : une fois le budget dépassé, la
/// lecture échoue (`InvalidData`) et la connexion se ferme.
#[derive(Debug)]
pub(crate) struct Metered<S> {
    inner: S,
    budget: ReadBudget,
}

impl<S> Metered<S> {
    pub(crate) fn new(inner: S, budget: ReadBudget) -> Self {
        Self { inner, budget }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Metered<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let polled = Pin::new(&mut this.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = polled {
            let read = buf.filled().len() - before;
            let remaining = this.budget.0.load(Ordering::Relaxed);
            if remaining != UNLIMITED {
                if read > remaining {
                    this.budget.0.store(0, Ordering::Relaxed);
                    buf.set_filled(before);
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "trop d'octets reçus avant l'admission",
                    )));
                }
                // Le budget n'est levé que par la passerelle, une fois la lecture rendue : pas de
                // course entre ce décompte et `lift`.
                this.budget.0.store(remaining - read, Ordering::Relaxed);
            }
        }
        polled
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Metered<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::command::{CommandFinished, CommandOutput, ExecContext, OutputStream};
    use rmm_protocol::eventlog::{EventCursor, EventLevel, EventLogPage};
    use rmm_protocol::files::{DirectoryListing, EntryKind, FileEntry, FileTransferResult};
    use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
    use rmm_protocol::help::{HelpOrigin, HelpRequest};
    use rmm_protocol::ids::{DeploymentId, JobId, RequestId, SessionId, TransferId};
    use rmm_protocol::inventory::{InstalledSoftware, OsInfo};
    use rmm_protocol::messages::{AgentError, AgentErrorCode, DisplayFailure, PackageStage};
    use rmm_protocol::package::{InstallUpdatesResult, PackageResult, UpdateInstallResult};
    use rmm_protocol::update::UpdateStatus;
    use serde_json::Value;
    use time::OffsetDateTime;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    fn info(hostname: String) -> AgentInfo {
        AgentInfo {
            agent_version: "0.1.0".into(),
            os: OsFamily::Linux,
            arch: Arch::X86_64,
            hostname,
            os_version: "12".into(),
            capabilities: vec![AgentCapability::Inventory],
            on_probation: false,
        }
    }

    #[test]
    fn un_texte_court_et_propre_reste_tel_quel() {
        let mut text = "PC-COMPTA-01 é".to_owned();
        clean_text(&mut text, 14);
        assert_eq!(text, "PC-COMPTA-01 é");
    }

    #[test]
    fn un_nom_d_hote_demesure_est_borne_sans_caractere_de_controle() {
        // Avant : le nom d'hôte de l'annonce allait tel quel au journal d'audit (#4).
        let mut announced = info(format!("PC\u{0}\n\u{1b}[31m{}", "é".repeat(1 << 20)));
        announced.agent_version = "9".repeat(10_000);
        clean_agent_info(&mut announced);
        assert_eq!(announced.hostname.chars().count(), MAX_HOSTNAME_CHARS);
        assert!(announced.hostname.starts_with("PC[31mé"));
        assert!(!announced.hostname.chars().any(char::is_control));
        assert_eq!(announced.agent_version.len(), MAX_VERSION_CHARS);
    }

    #[test]
    fn un_inventaire_demesure_est_borne_champ_par_champ() {
        // Avant : chaque champ texte de l'inventaire était écrit tel quel en base (#94).
        let huge = "x".repeat(3 << 20);
        let mut inventory = Inventory {
            collected_at: OffsetDateTime::UNIX_EPOCH,
            hostname: huge.clone(),
            domain: Some(huge.clone()),
            os: OsInfo {
                family: OsFamily::Windows,
                name: huge.clone(),
                version: huge.clone(),
                build: "26100\r\n".into(),
                arch: Arch::X86_64,
            },
            hardware: None,
            disks: Vec::new(),
            network: Vec::new(),
            logged_on_users: vec!["u".into(); 10_000],
            boot_time: None,
            software: vec![InstalledSoftware {
                name: huge.clone(),
                version: Some(huge.clone()),
                publisher: Some(huge),
                install_date: None,
            }],
            mobile: None,
        };
        clean_inventory(&mut inventory);
        assert_eq!(inventory.hostname.len(), MAX_HOSTNAME_CHARS);
        assert_eq!(inventory.domain.as_deref().map(str::len), Some(255));
        assert_eq!(inventory.os.name.len(), MAX_FIELD_CHARS);
        assert_eq!(inventory.os.build, "26100");
        assert_eq!(inventory.logged_on_users.len(), MAX_INVENTORY_ITEMS);
        let software = &inventory.software[0];
        assert_eq!(software.name.len(), MAX_SOFTWARE_FIELD_CHARS);
        assert_eq!(software.publisher.as_deref().map(str::len), Some(512));
    }

    #[test]
    fn le_message_d_erreur_d_un_agent_est_borne() {
        let mut message = AgentMessage::Error {
            correlation: Correlation::None,
            error: AgentError {
                code: AgentErrorCode::Internal,
                message: "e".repeat(4 << 20),
            },
        };
        clean_message(&mut message);
        let AgentMessage::Error { error, .. } = message else {
            panic!("erreur attendue");
        };
        assert_eq!(error.message.len(), MAX_MESSAGE_CHARS);
    }

    /// Texte démesuré, avec des caractères de contrôle (NUL, échappement ANSI, saut de ligne) :
    /// au-delà de toutes les bornes, chemins compris.
    fn huge() -> String {
        format!("\u{0}\u{1b}[31m\nA{}Z", "é".repeat(70_000))
    }

    fn huge_listing() -> DirectoryListing {
        DirectoryListing {
            path: None,
            parent: None,
            entries: vec![FileEntry {
                name: huge(),
                path: huge(),
                kind: EntryKind::File,
                size: Some(1),
                modified: None,
            }],
            truncated: false,
            skipped: 0,
        }
    }

    fn huge_inventory() -> Box<Inventory> {
        Box::new(Inventory {
            collected_at: OffsetDateTime::UNIX_EPOCH,
            hostname: huge(),
            domain: Some(huge()),
            os: OsInfo {
                family: OsFamily::Windows,
                name: huge(),
                version: huge(),
                build: huge(),
                arch: Arch::X86_64,
            },
            hardware: None,
            disks: Vec::new(),
            network: Vec::new(),
            logged_on_users: vec![huge()],
            boot_time: None,
            software: vec![InstalledSoftware {
                name: huge(),
                version: Some(huge()),
                publisher: Some(huge()),
                install_date: Some(huge()),
            }],
            mobile: None,
        })
    }

    fn huge_event() -> EventRecord {
        EventRecord {
            record_id: 1,
            log: huge(),
            provider: huge(),
            event_id: 7,
            level: EventLevel::Error,
            time_created: OffsetDateTime::UNIX_EPOCH,
            computer: huge(),
            user_sid: Some(huge()),
            task: Some(huge()),
            keywords: Some(huge()),
            message: Some(huge()),
            raw_xml: huge(),
            reduced: false,
            time_unknown: false,
        }
    }

    fn small_event() -> EventRecord {
        EventRecord {
            log: "System".into(),
            provider: "p".into(),
            computer: "PC".into(),
            user_sid: None,
            task: None,
            keywords: None,
            message: None,
            raw_xml: "<Event/>".into(),
            ..huge_event()
        }
    }

    /// Rang de chaque variante. Le `match` est exhaustif : une variante ajoutée au protocole ne
    /// compile pas tant qu'elle n'a pas de rang, puis le test échoue tant qu'elle n'a pas
    /// d'échantillon dans [`oversized_messages`].
    fn variant_rank(message: &AgentMessage) -> usize {
        match message {
            AgentMessage::Pong { .. } => 0,
            AgentMessage::Inventory { .. } => 1,
            AgentMessage::CommandOutput(_) => 2,
            AgentMessage::CommandFinished(_) => 3,
            AgentMessage::EventLogPage { .. } => 4,
            AgentMessage::WindowsUpdates { .. } => 5,
            AgentMessage::WindowsUpdatesInstalled(_) => 6,
            AgentMessage::PackageProgress { .. } => 7,
            AgentMessage::PackageResult(_) => 8,
            AgentMessage::FileTransferResult(_) => 9,
            AgentMessage::FilesResponse { .. } => 10,
            AgentMessage::ChannelRefused { .. } => 11,
            AgentMessage::UpdateStatus(_) => 12,
            AgentMessage::HelpRequest(_) => 13,
            AgentMessage::Error { .. } => 14,
            AgentMessage::Unknown => 15,
        }
    }
    const VARIANTS: usize = 16;

    /// Pour chaque variante, au moins un message dont chaque texte libre est démesuré.
    fn oversized_messages() -> Vec<AgentMessage> {
        let now = OffsetDateTime::UNIX_EPOCH;
        let failed_install = || InstallStatus::Failed { reason: huge() };
        vec![
            AgentMessage::Pong { seq: 1 },
            AgentMessage::Inventory {
                request_id: Some(RequestId::new_random()),
                inventory: huge_inventory(),
            },
            AgentMessage::CommandOutput(CommandOutput {
                job_id: JobId::new_random(),
                seq: 0,
                stream: OutputStream::Stdout,
                data: huge(),
            }),
            AgentMessage::CommandFinished(CommandFinished {
                job_id: JobId::new_random(),
                status: CommandStatus::Failed { reason: huge() },
                context: ExecContext::System,
                started_at: now,
                duration_ms: 1,
                output_truncated: false,
            }),
            AgentMessage::EventLogPage {
                request_id: RequestId::new_random(),
                page: EventLogPage {
                    records: std::iter::once(huge_event())
                        .chain(std::iter::repeat_n(
                            small_event(),
                            MAX_PAGE_SIZE as usize + 4,
                        ))
                        .collect(),
                    next_cursor: Some(EventCursor {
                        before_record_id: 1,
                    }),
                    page_size: 1,
                },
            },
            AgentMessage::WindowsUpdates {
                request_id: RequestId::new_random(),
                updates: vec![
                    WindowsUpdate {
                        update_id: huge(),
                        revision: 1,
                        title: huge(),
                        kb_article_ids: vec![huge()],
                        classification: Some(huge()),
                        severity: Some(huge()),
                        size_bytes: None,
                        is_downloaded: false,
                        reboot_required: false,
                    },
                    WindowsUpdate {
                        update_id: "a1b2c3d4-0000-4000-8000-000000000001".into(),
                        revision: 1,
                        title: huge(),
                        kb_article_ids: std::iter::once(huge())
                            .chain(std::iter::repeat_n("KB1".to_owned(), MAX_INVENTORY_ITEMS))
                            .collect(),
                        classification: Some(huge()),
                        severity: Some(huge()),
                        size_bytes: Some(1),
                        is_downloaded: true,
                        reboot_required: true,
                    },
                ],
            },
            AgentMessage::WindowsUpdatesInstalled(InstallUpdatesResult {
                deployment_id: DeploymentId::new_random(),
                results: (0..MAX_UPDATE_IDS + 10)
                    .map(|i| UpdateInstallResult {
                        update_id: if i == 0 { huge() } else { format!("u{i}") },
                        status: if i < 2 {
                            failed_install()
                        } else {
                            InstallStatus::TimedOut
                        },
                        hresult: None,
                    })
                    .collect(),
                reboot_required: false,
                started_at: now,
                duration_ms: 1,
                attempt: Some(1),
            }),
            AgentMessage::PackageProgress {
                deployment_id: DeploymentId::new_random(),
                stage: PackageStage::Installing,
            },
            AgentMessage::PackageResult(PackageResult {
                deployment_id: DeploymentId::new_random(),
                status: failed_install(),
                exit_code: Some(1),
                started_at: now,
                duration_ms: 1,
                log_tail: huge(),
                attempt: Some(1),
            }),
            AgentMessage::PackageResult(PackageResult {
                deployment_id: DeploymentId::new_random(),
                status: InstallStatus::Cancelled { detail: huge() },
                exit_code: None,
                started_at: now,
                duration_ms: 1,
                log_tail: String::new(),
                attempt: None,
            }),
            AgentMessage::FileTransferResult(FileTransferResult {
                transfer_id: TransferId::new_random(),
                session_id: Some(SessionId::new_random()),
                status: TransferStatus::Failed {
                    reason: huge(),
                    code: Some(FilesErrorCode::Io),
                },
            }),
            AgentMessage::FilesResponse {
                request_id: RequestId::new_random(),
                response: FilesResponse::Failed(FilesError {
                    code: FilesErrorCode::Redirected,
                    message: huge(),
                    canonical: Some(huge()),
                }),
            },
            AgentMessage::FilesResponse {
                request_id: RequestId::new_random(),
                response: FilesResponse::Listing(huge_listing()),
            },
            AgentMessage::FilesResponse {
                request_id: RequestId::new_random(),
                response: FilesResponse::Listing(DirectoryListing {
                    path: Some(huge()),
                    ..huge_listing()
                }),
            },
            AgentMessage::FilesResponse {
                request_id: RequestId::new_random(),
                response: FilesResponse::Created { path: huge() },
            },
            AgentMessage::FilesResponse {
                request_id: RequestId::new_random(),
                response: FilesResponse::Deleted { path: huge() },
            },
            AgentMessage::ChannelRefused {
                session_id: SessionId::new_random(),
                reason: ChannelRefusal::DisplayUnavailable {
                    cause: DisplayFailure::Other,
                    detail: huge(),
                },
            },
            AgentMessage::ChannelRefused {
                session_id: SessionId::new_random(),
                reason: ChannelRefusal::Failed { detail: huge() },
            },
            AgentMessage::UpdateStatus(UpdateStatus {
                version: huge(),
                state: UpdateState::RolledBack {
                    failed_version: huge(),
                    reason: Some(huge()),
                },
            }),
            AgentMessage::UpdateStatus(UpdateStatus {
                version: huge(),
                state: UpdateState::Rejected { reason: huge() },
            }),
            AgentMessage::HelpRequest(HelpRequest {
                requested_at: now,
                origin: HelpOrigin::Home,
                message: Some(huge()),
            }),
            AgentMessage::Error {
                correlation: Correlation::Update(huge()),
                error: AgentError {
                    code: AgentErrorCode::Internal,
                    message: huge(),
                },
            },
            AgentMessage::Unknown,
        ]
    }

    /// Champs que [`clean_message`] laisse volontairement entiers (motif dans sa documentation).
    const EXEMPT: [(&str, &str); 3] = [
        ("command_output", "/data"),
        ("help_request", "/message"),
        ("event_log_page", "/page/records/[]/raw_xml"),
    ];
    /// Textes de plusieurs lignes et leur borne.
    const MULTILINE: [(&str, &str, usize); 2] = [
        ("package_result", "/log_tail", MAX_LOG_TAIL_CHARS),
        (
            "event_log_page",
            "/page/records/[]/message",
            MAX_EVENT_MESSAGE_CHARS,
        ),
    ];

    fn check_bounds(kind: &str, path: &str, value: &Value) {
        match value {
            Value::String(text) => {
                if EXEMPT.contains(&(kind, path)) {
                    return;
                }
                let chars = text.chars().count();
                if let Some(&(_, _, max)) =
                    MULTILINE.iter().find(|(k, p, _)| *k == kind && *p == path)
                {
                    assert!(chars <= max, "{kind}{path} : {chars} caractères");
                    assert!(
                        !text.chars().any(is_stray_control),
                        "{kind}{path} : caractère de contrôle"
                    );
                } else {
                    assert!(
                        chars <= MAX_MESSAGE_CHARS,
                        "{kind}{path} : {chars} caractères"
                    );
                    assert!(
                        !text.chars().any(char::is_control),
                        "{kind}{path} : caractère de contrôle"
                    );
                }
            }
            Value::Array(items) => {
                assert!(
                    items.len() <= MAX_LISTING_ENTRIES,
                    "{kind}{path} : {} éléments",
                    items.len()
                );
                for item in items {
                    check_bounds(kind, &format!("{path}/[]"), item);
                }
            }
            Value::Object(fields) => {
                for (key, field) in fields {
                    check_bounds(kind, &format!("{path}/{key}"), field);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }

    #[test]
    fn chaque_variante_d_un_message_d_agent_est_bornee_apres_nettoyage() {
        // Avant : seules quatre variantes étaient nettoyées, les autres passaient entières (#116).
        let samples = oversized_messages();
        let mut covered = [false; VARIANTS];
        for mut message in samples {
            let rank = variant_rank(&message);
            assert!(rank < VARIANTS, "variante sans échantillon : rang {rank}");
            covered[rank] = true;
            clean_message(&mut message);
            let value = serde_json::to_value(&message).expect("sérialisation");
            let kind = value
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned();
            check_bounds(&kind, "", &value);
        }
        assert!(
            covered.iter().all(|seen| *seen),
            "variantes sans échantillon : {covered:?}"
        );
    }

    #[test]
    fn les_motifs_d_echec_audites_et_enregistres_sont_bornes() {
        let mut finished = AgentMessage::CommandFinished(CommandFinished {
            job_id: JobId::new_random(),
            status: CommandStatus::Failed { reason: huge() },
            context: ExecContext::System,
            started_at: OffsetDateTime::UNIX_EPOCH,
            duration_ms: 1,
            output_truncated: false,
        });
        clean_message(&mut finished);
        let AgentMessage::CommandFinished(CommandFinished {
            status: CommandStatus::Failed { reason },
            ..
        }) = finished
        else {
            panic!("fin de commande attendue");
        };
        assert_eq!(reason.chars().count(), MAX_MESSAGE_CHARS);
        assert!(reason.starts_with("[31mA"), "{reason:?}");

        let mut files = AgentMessage::FilesResponse {
            request_id: RequestId::new_random(),
            response: FilesResponse::Failed(FilesError::new(FilesErrorCode::Io, huge())),
        };
        clean_message(&mut files);
        let AgentMessage::FilesResponse {
            response: FilesResponse::Failed(error),
            ..
        } = files
        else {
            panic!("échec attendu");
        };
        assert_eq!(error.message.chars().count(), MAX_MESSAGE_CHARS);
    }

    #[test]
    fn la_fin_du_journal_d_installeur_garde_ses_lignes_et_sa_fin() {
        let mut log = format!(
            "{}\r\n\tligne\u{7}\nerreur 1603",
            "x".repeat(MAX_LOG_TAIL_CHARS)
        );
        clean_multiline(&mut log, MAX_LOG_TAIL_CHARS, true);
        assert_eq!(log.chars().count(), MAX_LOG_TAIL_CHARS);
        assert!(
            log.ends_with("\r\n\tligne\nerreur 1603"),
            "{:?}",
            &log[log.len() - 30..]
        );

        let mut short = "a\nb\tc".to_owned();
        clean_multiline(&mut short, 10, true);
        assert_eq!(short, "a\nb\tc");
    }

    #[test]
    fn un_chemin_hors_borne_est_ecarte_jamais_reecrit() {
        let ok = |name: &str| FileEntry {
            name: name.into(),
            path: format!("/srv/{name}"),
            kind: EntryKind::File,
            size: Some(1),
            modified: None,
        };
        let long = "p".repeat(MAX_PATH_BYTES + 1);
        let mut listing = AgentMessage::FilesResponse {
            request_id: RequestId::new_random(),
            response: FilesResponse::Listing(DirectoryListing {
                path: Some("/srv".into()),
                parent: Some("/".into()),
                entries: vec![ok("a"), ok(&long), ok("b\u{1b}c")],
                truncated: false,
                skipped: 0,
            }),
        };
        clean_message(&mut listing);
        let AgentMessage::FilesResponse {
            response: FilesResponse::Listing(listing),
            ..
        } = listing
        else {
            panic!("liste attendue");
        };
        // L'entrée hors borne est retirée ; un nom de fichier légitime avec un caractère de
        // contrôle reste tel quel : il est renvoyé au poste pour désigner ce fichier.
        let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a", "b\u{1b}c"]);
        assert!(listing.truncated);

        let mut created = AgentMessage::FilesResponse {
            request_id: RequestId::new_random(),
            response: FilesResponse::Created { path: long },
        };
        clean_message(&mut created);
        let AgentMessage::FilesResponse {
            response: FilesResponse::Failed(error),
            ..
        } = created
        else {
            panic!("échec attendu");
        };
        assert_eq!(error.code, FilesErrorCode::Protocol);

        let mut redirected = AgentMessage::FilesResponse {
            request_id: RequestId::new_random(),
            response: FilesResponse::Failed(FilesError::redirected("/srv/vrai".into())),
        };
        let expected = redirected.clone();
        clean_message(&mut redirected);
        assert_eq!(redirected, expected);
    }

    #[test]
    fn un_correctif_a_l_identifiant_hors_borne_est_ecarte() {
        let mut updates = oversized_messages()
            .into_iter()
            .find(|message| matches!(message, AgentMessage::WindowsUpdates { .. }))
            .expect("échantillon");
        clean_message(&mut updates);
        let AgentMessage::WindowsUpdates { updates, .. } = updates else {
            panic!("correctifs attendus");
        };
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].update_id, "a1b2c3d4-0000-4000-8000-000000000001");
        assert_eq!(updates[0].title.chars().count(), MAX_SOFTWARE_FIELD_CHARS);
        assert_eq!(updates[0].kb_article_ids.len(), MAX_INVENTORY_ITEMS);
    }

    #[test]
    fn le_seau_rend_l_attente_de_la_dette() {
        let start = Instant::now();
        let mut bucket = TokenBucket::new(10.0, 5.0, start);
        for _ in 0..10 {
            assert_eq!(bucket.take(1.0, start), Duration::ZERO);
        }
        // Onze messages d'un coup : la dette d'un jeton se rembourse en 200 ms.
        let wait = bucket.take(1.0, start);
        assert!(
            wait.abs_diff(Duration::from_millis(200)) < Duration::from_millis(1),
            "{wait:?}"
        );
        assert!(!bucket.try_take(1.0, start));
        // Une seconde plus tard, cinq jetons sont rendus, moins la dette.
        assert!(bucket.try_take(4.0, start + Duration::from_secs(1)));
        assert!(!bucket.try_take(1.0, start + Duration::from_secs(1)));
    }

    #[test]
    fn une_cle_n_est_retenue_qu_une_fois_par_fenetre() {
        let start = Instant::now();
        let keys = RecentKeys::new(Duration::from_secs(60), 2);
        assert!(keys.note("a", start));
        assert!(!keys.note("a", start + Duration::from_secs(59)));
        assert!(keys.contains("a", start + Duration::from_secs(59)));
        assert!(keys.note("a", start + Duration::from_secs(61)));
        // Table pleine : la plus ancienne sort, la table ne grossit pas.
        assert!(keys.note("b", start + Duration::from_secs(62)));
        assert!(keys.note("c", start + Duration::from_secs(63)));
        assert!(!keys.contains("a", start + Duration::from_secs(63)));
        assert!(keys.contains("c", start + Duration::from_secs(63)));
        assert_eq!(lock(&keys.seen).len(), 2);
    }

    #[tokio::test]
    async fn le_budget_de_lecture_coupe_puis_se_leve() {
        let (mut client, server) = tokio::io::duplex(1 << 20);
        let budget = ReadBudget::new(10);
        let mut metered = Metered::new(server, budget.clone());
        client.write_all(b"0123456789").await.expect("écriture");
        let mut first = [0u8; 10];
        metered
            .read_exact(&mut first)
            .await
            .expect("dans le budget");
        client.write_all(b"x").await.expect("écriture");
        let mut more = [0u8; 1];
        let refused = metered.read_exact(&mut more).await;
        assert_eq!(
            refused.map_err(|e| e.kind()).err(),
            Some(io::ErrorKind::InvalidData)
        );

        let (mut client, server) = tokio::io::duplex(1 << 20);
        let budget = ReadBudget::new(10);
        let mut metered = Metered::new(server, budget.clone());
        budget.lift();
        client.write_all(&[7u8; 4096]).await.expect("écriture");
        let mut all = [0u8; 4096];
        metered.read_exact(&mut all).await.expect("budget levé");
    }

    /// Le plafonnement ne fait que réduire ce qui reste : il ne relève ni un budget entamé ni un
    /// budget levé par erreur au-dessus de sa valeur (#158).
    #[tokio::test]
    async fn le_plafond_du_budget_ne_fait_que_le_reduire() {
        let (mut client, server) = tokio::io::duplex(1 << 20);
        let budget = ReadBudget::new(10);
        let mut metered = Metered::new(server, budget.clone());
        budget.cap(4);
        client.write_all(b"0123").await.expect("écriture");
        let mut first = [0u8; 4];
        metered
            .read_exact(&mut first)
            .await
            .expect("dans le plafond");
        client.write_all(b"x").await.expect("écriture");
        let mut more = [0u8; 1];
        let refused = metered.read_exact(&mut more).await;
        assert_eq!(
            refused.map_err(|e| e.kind()).err(),
            Some(io::ErrorKind::InvalidData)
        );

        // Un plafond plus haut que ce qui reste ne rend rien.
        let (mut client, server) = tokio::io::duplex(1 << 20);
        let budget = ReadBudget::new(3);
        let mut metered = Metered::new(server, budget.clone());
        budget.cap(1 << 20);
        client.write_all(b"0123").await.expect("écriture");
        let mut four = [0u8; 4];
        assert!(metered.read_exact(&mut four).await.is_err());
    }
}
