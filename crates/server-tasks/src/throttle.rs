//! Débit global des téléchargements de binaires (lot 5 critère 5, P5).
//!
//! Un seul limiteur, partagé par tous les téléchargements en cours : la somme de leurs débits ne
//! dépasse pas le plafond, quel que soit le nombre de machines servies. Principe de la « date
//! d'arrivée théorique » : chaque morceau réserve sa place dans le temps (`taille / débit`) à la
//! suite des précédents, puis attend son tour. Les réservations sont servies dans l'ordre, sans
//! verrou tenu pendant l'attente.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// Limiteur de débit partagé.
#[derive(Debug)]
pub struct Throttle {
    /// Octets par seconde ; `0` : pas de limite.
    rate: u64,
    /// Date à laquelle le prochain octet pourra partir.
    next_free: Mutex<Option<Instant>>,
}

impl Throttle {
    /// `bytes_per_sec` : plafond global ; `0` désactive la limite.
    pub fn new(bytes_per_sec: u64) -> Self {
        Self {
            rate: bytes_per_sec,
            next_free: Mutex::new(None),
        }
    }

    pub fn rate(&self) -> u64 {
        self.rate
    }

    /// Durée d'émission de `bytes` octets au débit plafond.
    fn cost(&self, bytes: usize) -> Duration {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        let nanos = u128::from(bytes) * 1_000_000_000 / u128::from(self.rate.max(1));
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    }

    /// Attend que `bytes` octets puissent partir sans dépasser le débit.
    pub async fn acquire(&self, bytes: usize) {
        if self.rate == 0 || bytes == 0 {
            return;
        }
        let cost = self.cost(bytes);
        let start = {
            let mut next = self
                .next_free
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            // Une ligne restée inactive ne cumule pas de crédit : on repart de maintenant.
            let start = next.map_or(now, |at| at.max(now));
            *next = Some(start + cost);
            start
        };
        tokio::time::sleep_until(start).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn le_debit_cumule_de_plusieurs_flux_reste_sous_le_plafond() {
        let throttle = std::sync::Arc::new(Throttle::new(1000));
        let begin = Instant::now();
        let mut tasks = Vec::new();
        for _ in 0..10 {
            let throttle = std::sync::Arc::clone(&throttle);
            tasks.push(tokio::spawn(async move {
                for _ in 0..10 {
                    throttle.acquire(100).await;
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
    async fn sans_plafond_rien_n_attend() {
        let throttle = Throttle::new(0);
        let begin = Instant::now();
        throttle.acquire(1 << 30).await;
        assert_eq!(begin.elapsed(), Duration::ZERO);
    }
}
