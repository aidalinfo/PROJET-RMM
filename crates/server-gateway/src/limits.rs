//! Bornes du plan agent : ce qu'un pair, authentifié ou non, peut faire consommer au serveur.
//!
//! - **Textes reçus d'un agent** ([`clean_agent_info`], [`clean_inventory`], [`clean_message`]) :
//!   longueur bornée, caractères de contrôle retirés, listes plafonnées, avant toute écriture en
//!   base, tout audit et toute diffusion (#4, #94). Une trame ne pèse pas plus de 4 Mio, mais un
//!   nom d'hôte de 4 Mio recopié dans chaque liste de machines et chaque entrée d'audit, si.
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

use rmm_protocol::handshake::AgentInfo;
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentMessage, ChannelRefusal};
use rmm_protocol::update::UpdateState;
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

/// Message d'agent, avant enregistrement, audit et diffusion : textes libres bornés.
pub(crate) fn clean_message(message: &mut AgentMessage) {
    match message {
        AgentMessage::Inventory { inventory, .. } => clean_inventory(inventory),
        AgentMessage::Error { error, .. } => clean_text(&mut error.message, MAX_MESSAGE_CHARS),
        AgentMessage::ChannelRefused {
            reason:
                ChannelRefusal::DisplayUnavailable { detail, .. } | ChannelRefusal::Failed { detail },
            ..
        } => clean_text(detail, MAX_MESSAGE_CHARS),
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
                _ => {}
            }
        }
        _ => {}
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
    use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
    use rmm_protocol::inventory::{InstalledSoftware, OsInfo};
    use rmm_protocol::messages::{AgentError, AgentErrorCode, Correlation};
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
}
