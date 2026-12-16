//! Débit et simultanéité des téléchargements de binaires (lot 5 critère 5, P5 ; CDC §7.5 ; #160).
//!
//! Un seul limiteur pour l'instance, mais réparti :
//!
//! - **Permis** ([`Throttle::admit`]) : un téléchargement n'est servi qu'avec un permis, pris
//!   après la vérification du jeton. Au plus [`MAX_DOWNLOADS_PER_TARGET`] flux simultanés par cible
//!   (le jeton d'un déploiement × machine ou d'une campagne × machine) et au plus `max_per_org` par
//!   organisation. Au-delà, refus immédiat : une organisation ne tient pas à elle seule les places
//!   de l'écouteur communes à toutes. Le permis est rendu quand le flux se termine ou est abandonné.
//! - **Débit à deux niveaux** ([`Admission::acquire`]) : chaque organisation active (au moins un
//!   flux en cours) a sa ligne, au débit `plafond / nombre d'organisations actives` ; un morceau
//!   passe sa ligne puis la ligne globale, au plafond. La somme des débits reste sous le plafond,
//!   et une organisation qui ouvre beaucoup de flux ne prend que sa part.
//! - **Pas de réservation avant l'attente** : un morceau ne prend sa place dans le temps qu'au
//!   moment de partir ; sinon il attend l'échéance de la ligne et réessaie. Un flux abandonné
//!   pendant son attente ne décale donc aucune échéance, et chaque ligne n'est jamais engagée au-delà
//!   d'un morceau (plus un crédit de [`MAX_CREDIT`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// Flux simultanés au plus pour une même cible (un même jeton). L'agent n'en ouvre qu'un ; le
/// second couvre une reprise (`Range`) arrivée avant que le serveur ait vu la coupure précédente.
pub const MAX_DOWNLOADS_PER_TARGET: usize = 2;
/// Flux simultanés au plus pour une organisation, par défaut (`RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG`).
pub const DEFAULT_MAX_DOWNLOADS_PER_ORG: usize = 128;
/// Borne haute de `RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG` : les places HTTP de l'écouteur agents
/// (`MAX_HTTP_CONNECTIONS` de la passerelle), communes à toutes les organisations.
pub const MAX_DOWNLOADS_PER_ORG_LIMIT: usize = 512;
/// Retard rattrapable par une ligne : un réveil tardif du minuteur ne fait pas perdre de débit,
/// mais une ligne restée inactive ne cumule pas plus que ce crédit.
const MAX_CREDIT: Duration = Duration::from_millis(50);

/// Refus d'un permis : trop de flux simultanés pour la cible ou pour l'organisation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Target,
    Organization,
}

/// Une ligne de débit : date à laquelle le prochain morceau pourra partir.
#[derive(Debug, Default)]
struct Line {
    next_free: Option<Instant>,
}

impl Line {
    /// Le morceau peut-il partir maintenant ? Sinon, date à attendre.
    fn ready_at(&self, now: Instant) -> Option<Instant> {
        self.next_free.filter(|at| *at > now)
    }

    /// Le morceau part maintenant et occupe la ligne pendant `cost`.
    fn take(&mut self, now: Instant, cost: Duration) {
        let floor = now.checked_sub(MAX_CREDIT).unwrap_or(now);
        let start = self.next_free.map_or(now, |at| at.max(floor));
        self.next_free = Some(start + cost);
    }
}

#[derive(Debug, Default)]
struct Organization {
    streams: usize,
    line: Line,
}

#[derive(Debug, Default)]
struct State {
    global: Line,
    organizations: HashMap<String, Organization>,
    targets: HashMap<String, usize>,
}

/// Limiteur partagé par tous les téléchargements de l'instance.
#[derive(Debug)]
pub struct Throttle {
    /// Octets par seconde ; `0` : pas de limite de débit (les plafonds de flux restent).
    rate: u64,
    max_per_org: usize,
    state: Mutex<State>,
}

impl Throttle {
    /// `bytes_per_sec` : plafond global ; `0` désactive la limite de débit. Plafond par
    /// organisation : [`DEFAULT_MAX_DOWNLOADS_PER_ORG`].
    pub fn new(bytes_per_sec: u64) -> Self {
        Self::with_max_per_org(bytes_per_sec, DEFAULT_MAX_DOWNLOADS_PER_ORG)
    }

    /// Comme [`Throttle::new`], avec `max_per_org` flux simultanés au plus par organisation.
    pub fn with_max_per_org(bytes_per_sec: u64, max_per_org: usize) -> Self {
        Self {
            rate: bytes_per_sec,
            max_per_org: max_per_org.max(1),
            state: Mutex::new(State::default()),
        }
    }

    pub fn rate(&self) -> u64 {
        self.rate
    }

    pub fn max_per_org(&self) -> usize {
        self.max_per_org
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Permis pour un flux de `org` vers `target` (clé de la cible, liée au jeton).
    pub fn admit(self: &Arc<Self>, org: &str, target: &str) -> Result<Admission, Busy> {
        let mut state = self.lock();
        if state.targets.get(target).copied().unwrap_or(0) >= MAX_DOWNLOADS_PER_TARGET {
            return Err(Busy::Target);
        }
        if state.organizations.get(org).map_or(0, |o| o.streams) >= self.max_per_org {
            return Err(Busy::Organization);
        }
        *state.targets.entry(target.to_owned()).or_default() += 1;
        state
            .organizations
            .entry(org.to_owned())
            .or_default()
            .streams += 1;
        Ok(Admission {
            throttle: Arc::clone(self),
            org: org.to_owned(),
            target: target.to_owned(),
        })
    }

    /// Durée d'émission de `bytes` octets au débit `rate`.
    fn cost(bytes: usize, rate: u64) -> Duration {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        let nanos = u128::from(bytes) * 1_000_000_000 / u128::from(rate.max(1));
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    }

    fn release(&self, org: &str, target: &str) {
        let mut state = self.lock();
        if let Some(count) = state.targets.get_mut(target) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                state.targets.remove(target);
            }
        }
        if let Some(organization) = state.organizations.get_mut(org) {
            organization.streams = organization.streams.saturating_sub(1);
            if organization.streams == 0 {
                state.organizations.remove(org);
            }
        }
    }
}

/// Permis d'un flux : rendu à sa destruction (fin du flux ou client parti).
#[derive(Debug)]
pub struct Admission {
    throttle: Arc<Throttle>,
    org: String,
    target: String,
}

impl Admission {
    /// Attend que `bytes` octets puissent partir sans dépasser ni la part de l'organisation, ni le
    /// plafond global. Rien n'est réservé tant que le morceau ne part pas : lâcher ce futur pendant
    /// l'attente ne décale aucune échéance.
    pub async fn acquire(&self, bytes: usize) {
        let rate = self.throttle.rate;
        if rate == 0 || bytes == 0 {
            return;
        }
        loop {
            let wait = {
                let mut guard = self.throttle.lock();
                // Emprunts disjoints des champs : ligne de l'organisation et ligne globale.
                let state = &mut *guard;
                let now = Instant::now();
                let active = u64::try_from(state.organizations.len().max(1)).unwrap_or(u64::MAX);
                let global_wait = state.global.ready_at(now);
                // L'organisation a toujours sa ligne tant que le permis vit ; sans elle, par
                // prudence, la ligne globale seule.
                let mut organization = state.organizations.get_mut(&self.org);
                let org_wait = organization.as_ref().and_then(|o| o.line.ready_at(now));
                match org_wait.max(global_wait) {
                    Some(at) => at,
                    None => {
                        if let Some(organization) = organization.as_mut() {
                            let share = (rate / active).max(1);
                            organization.line.take(now, Throttle::cost(bytes, share));
                        }
                        state.global.take(now, Throttle::cost(bytes, rate));
                        return;
                    }
                }
            };
            tokio::time::sleep_until(wait).await;
        }
    }
}

impl Drop for Admission {
    fn drop(&mut self) {
        self.throttle.release(&self.org, &self.target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIB: usize = 1024;

    fn throttle(rate: u64) -> Arc<Throttle> {
        Arc::new(Throttle::new(rate))
    }

    #[tokio::test(start_paused = true)]
    async fn le_debit_cumule_de_plusieurs_flux_reste_sous_le_plafond() {
        let throttle = throttle(1000);
        let begin = Instant::now();
        let mut tasks = Vec::new();
        for i in 0..10 {
            let admission = throttle
                .admit("org", &format!("cible-{i}"))
                .expect("permis");
            tasks.push(tokio::spawn(async move {
                for _ in 0..10 {
                    admission.acquire(100).await;
                }
            }));
        }
        for task in tasks {
            task.await.expect("tâche");
        }
        // 10 flux × 10 morceaux × 100 octets = 10 000 octets à 1 000 o/s : le dernier morceau part
        // 9,9 s après le premier.
        let elapsed = begin.elapsed();
        assert!(elapsed >= Duration::from_millis(9_900), "{elapsed:?}");
        assert!(elapsed < Duration::from_millis(10_100), "{elapsed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn plusieurs_organisations_restent_sous_le_plafond_global() {
        let throttle = throttle(1000);
        let begin = Instant::now();
        let mut tasks = Vec::new();
        for i in 0..4 {
            let admission = throttle
                .admit(&format!("org-{i}"), &format!("cible-{i}"))
                .expect("permis");
            tasks.push(tokio::spawn(async move {
                for _ in 0..10 {
                    admission.acquire(100).await;
                }
            }));
        }
        for task in tasks {
            task.await.expect("tâche");
        }
        // 4 000 octets à 1 000 o/s, quelle que soit la répartition.
        let elapsed = begin.elapsed();
        assert!(elapsed >= Duration::from_millis(3_500), "{elapsed:?}");
        assert!(elapsed < Duration::from_millis(4_200), "{elapsed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn sans_plafond_rien_n_attend() {
        let throttle = throttle(0);
        let admission = throttle.admit("org", "cible").expect("permis");
        let begin = Instant::now();
        admission.acquire(1 << 30).await;
        assert_eq!(begin.elapsed(), Duration::ZERO);
    }

    /// #160 : 50 flux pour l'organisation A, 1 pour B ; B garde au moins la moitié du débit.
    #[tokio::test(start_paused = true)]
    async fn une_organisation_aux_nombreux_flux_ne_prive_pas_les_autres_de_leur_part() {
        const RATE: u64 = 20 * 1024 * 1024;
        const CHUNK: usize = 64 * KIB;
        const B_TOTAL: usize = 16 * 1024 * KIB;
        let throttle = throttle(RATE);
        let mut flood = Vec::new();
        for i in 0..50 {
            let admission = throttle.admit("org-a", &format!("a-{i}")).expect("permis");
            flood.push(tokio::spawn(async move {
                loop {
                    admission.acquire(CHUNK).await;
                }
            }));
        }
        // A occupe déjà toute la ligne quand B commence.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let victim = throttle.admit("org-b", "b-0").expect("permis");
        let begin = Instant::now();
        let mut sent = 0;
        while sent < B_TOTAL {
            victim.acquire(CHUNK).await;
            sent += CHUNK;
        }
        let elapsed = begin.elapsed().as_secs_f64();
        for task in flood {
            task.abort();
        }
        let measured = B_TOTAL as f64 / elapsed;
        assert!(
            // La moitié, au crédit de rattrapage d'une ligne près.
            measured >= RATE as f64 / 2.0 * 0.9,
            "B n'obtient que {measured:.0} o/s sur {RATE} o/s"
        );
    }

    /// #160 : un flux abandonné pendant son attente ne décale pas l'échéance des autres.
    #[tokio::test(start_paused = true)]
    async fn un_flux_abandonne_ne_decale_pas_l_echeance() {
        let throttle = throttle(1000);
        let first = throttle.admit("org", "cible-0").expect("permis");
        let begin = Instant::now();
        // Part immédiatement, occupe la ligne pendant 1 s.
        first.acquire(1000).await;
        // Des flux qui attendent leur tour, puis abandonnent (client parti).
        for i in 1..=10 {
            let admission = throttle
                .admit("org", &format!("cible-{i}"))
                .expect("permis");
            let attempt =
                tokio::time::timeout(Duration::from_millis(10), admission.acquire(1000)).await;
            assert!(attempt.is_err(), "le morceau ne devait pas partir");
        }
        // Le suivant part à l'échéance du premier morceau, pas 10 s plus tard.
        first.acquire(100).await;
        let elapsed = begin.elapsed();
        assert!(elapsed >= Duration::from_millis(1_000), "{elapsed:?}");
        assert!(elapsed < Duration::from_millis(1_100), "{elapsed:?}");
    }

    /// #160 : la (M+1)e connexion d'un même jeton est refusée, admise à nouveau une fois un flux
    /// rendu.
    #[test]
    fn une_cible_ne_tient_qu_un_petit_nombre_de_flux() {
        let throttle = throttle(1000);
        let held: Vec<_> = (0..MAX_DOWNLOADS_PER_TARGET)
            .map(|_| throttle.admit("org", "jeton").expect("permis"))
            .collect();
        assert_eq!(throttle.admit("org", "jeton").err(), Some(Busy::Target));
        // Une autre cible de la même organisation n'est pas concernée.
        assert!(throttle.admit("org", "autre").is_ok());
        drop(held);
        assert!(throttle.admit("org", "jeton").is_ok());
    }

    #[test]
    fn une_organisation_ne_depasse_pas_son_plafond_de_flux() {
        let throttle = Arc::new(Throttle::with_max_per_org(1000, 3));
        let mut held: Vec<_> = (0..3)
            .map(|i| throttle.admit("org-a", &format!("a-{i}")).expect("permis"))
            .collect();
        assert_eq!(
            throttle.admit("org-a", "a-3").err(),
            Some(Busy::Organization)
        );
        // Les autres organisations gardent leurs places.
        assert!(throttle.admit("org-b", "b-0").is_ok());
        drop(held.pop());
        assert!(throttle.admit("org-a", "a-3").is_ok());
    }

    #[test]
    fn les_permis_rendus_ne_laissent_rien_en_memoire() {
        let throttle = throttle(1000);
        let admission = throttle.admit("org", "cible").expect("permis");
        drop(admission);
        let state = throttle.lock();
        assert!(state.organizations.is_empty());
        assert!(state.targets.is_empty());
    }
}
