//! Limites de débit d'une jambe : seau à jetons. Une jambe qui dépasse son débit est **ralentie**
//! (on cesse de lire son WebSocket, la contre-pression TCP fait le reste), pas coupée : un collage
//! de texte volumineux ne doit pas fermer le terminal.

use std::time::Duration;

use tokio::time::Instant;

/// Seau à jetons : `rate` unités par seconde, rafale de `rate` unités au plus.
#[derive(Debug)]
pub(crate) struct TokenBucket {
    rate: f64,
    tokens: f64,
    last: Instant,
}

impl TokenBucket {
    pub(crate) fn new(rate_per_sec: u32) -> Self {
        let rate = f64::from(rate_per_sec.max(1));
        Self {
            rate,
            tokens: rate,
            last: Instant::now(),
        }
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.rate).min(self.rate);
        self.last = now;
    }

    /// Délai à attendre avant de pouvoir consommer `amount` unités (zéro si c'est possible tout de
    /// suite). Consomme les unités : un montant supérieur à la rafale est accepté, et la dette est
    /// remboursée par l'attente.
    pub(crate) fn take(&mut self, amount: u64) -> Duration {
        self.refill(Instant::now());
        // Montants bornés par MAX_RELAY_FRAME_BYTES : la conversion est exacte.
        self.tokens -= amount as f64;
        if self.tokens >= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64(-self.tokens / self.rate)
        }
    }

    /// Consomme `amount` unités, en attendant si nécessaire.
    pub(crate) async fn acquire(&mut self, amount: u64) {
        let wait = self.take(amount);
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

/// Seau d'événements : `capacity` jetons au plus, `rate` jetons rendus par seconde. Contrairement à
/// [`TokenBucket`], rien n'est pris à crédit : une prise sans jeton est refusée, et l'appelant
/// écarte l'événement.
#[derive(Debug)]
pub(crate) struct EventBucket {
    capacity: f64,
    rate: f64,
    tokens: f64,
    last: Instant,
}

impl EventBucket {
    pub(crate) fn new(capacity: f64, rate: f64, now: Instant) -> Self {
        Self {
            capacity,
            rate,
            tokens: capacity,
            last: now,
        }
    }

    /// Prend un jeton s'il en reste un ; sinon ne prend rien et rend `false`.
    pub(crate) fn try_take(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.rate).min(self.capacity);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_seau_d_evenements_refuse_au_dela_de_la_rafale_puis_se_recharge() {
        let start = Instant::now();
        let mut bucket = EventBucket::new(3.0, 0.1, start);
        assert!((0..3).all(|_| bucket.try_take(start)), "rafale de 3");
        assert!(!bucket.try_take(start), "rien à crédit");
        assert!(
            !bucket.try_take(start + Duration::from_secs(9)),
            "0,9 jeton après 9 s"
        );
        assert!(
            bucket.try_take(start + Duration::from_secs(10)),
            "un jeton par 10 s"
        );
        assert!(!bucket.try_take(start + Duration::from_secs(10)));
        assert!(
            (0..3).all(|_| bucket.try_take(start + Duration::from_secs(3_600))),
            "recharge plafonnée à la rafale"
        );
        assert!(!bucket.try_take(start + Duration::from_secs(3_600)));
    }

    #[tokio::test(start_paused = true)]
    async fn le_seau_laisse_passer_la_rafale_puis_ralentit() {
        let mut bucket = TokenBucket::new(100);
        assert_eq!(bucket.take(60), Duration::ZERO);
        assert_eq!(bucket.take(40), Duration::ZERO);
        let wait = bucket.take(50);
        assert!(
            (wait.as_secs_f64() - 0.5).abs() < 1e-6,
            "50 unités à 100/s : {wait:?}"
        );
        tokio::time::advance(Duration::from_secs(10)).await;
        assert_eq!(
            bucket.take(100),
            Duration::ZERO,
            "rafale plafonnée, dette remboursée"
        );
        let start = Instant::now();
        bucket.acquire(200).await;
        assert!(Instant::now() - start >= Duration::from_secs(2));
    }
}
