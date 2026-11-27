//! Cadence et débit adaptatifs. Le technicien fixe un plafond (`quality`) ; sous ce plafond, le
//! débit baisse dès que le réseau ne suit plus (file des images vers le relais pleine : une image a
//! été sautée) et remonte doucement quand tout passe. Portable, horloge passée en paramètre.

use std::time::{Duration, Instant};

use rmm_protocol::desktop::{MAX_BITRATE_KBPS, MAX_FPS, MIN_BITRATE_KBPS, MIN_FPS};

/// Plafond par défaut, avant tout message `quality` du navigateur.
pub const DEFAULT_MAX_KBPS: u32 = 4000;
pub const DEFAULT_MAX_FPS: u8 = 30;
/// Durée sans encombrement avant de remonter le débit.
const RAISE_AFTER: Duration = Duration::from_secs(2);

/// Débit cible de l'encodeur.
#[derive(Debug, Clone)]
pub struct RateControl {
    max_kbps: u32,
    kbps: u32,
    calm_since: Option<Instant>,
}

impl Default for RateControl {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_KBPS)
    }
}

impl RateControl {
    pub fn new(max_kbps: u32) -> Self {
        let max_kbps = max_kbps.clamp(MIN_BITRATE_KBPS, MAX_BITRATE_KBPS);
        Self {
            max_kbps,
            kbps: max_kbps,
            calm_since: None,
        }
    }

    pub fn kbps(&self) -> u32 {
        self.kbps
    }

    pub fn max_kbps(&self) -> u32 {
        self.max_kbps
    }

    /// Nouveau plafond demandé par le technicien.
    pub fn set_max(&mut self, max_kbps: u32) {
        self.max_kbps = max_kbps.clamp(MIN_BITRATE_KBPS, MAX_BITRATE_KBPS);
        self.kbps = self.kbps.min(self.max_kbps);
    }

    /// Une image n'a pas pu partir : le débit baisse de 30 %.
    pub fn congested(&mut self, now: Instant) {
        self.kbps = (self.kbps * 7 / 10).max(MIN_BITRATE_KBPS);
        self.calm_since = Some(now);
    }

    /// Une image est partie : après [`RAISE_AFTER`] sans encombrement, le débit remonte de 10 %.
    pub fn delivered(&mut self, now: Instant) {
        let since = *self.calm_since.get_or_insert(now);
        if now.duration_since(since) >= RAISE_AFTER && self.kbps < self.max_kbps {
            self.kbps = (self.kbps + self.kbps / 10).clamp(MIN_BITRATE_KBPS, self.max_kbps);
            self.calm_since = Some(now);
        }
    }
}

/// Cadence plafonnée : une capture au plus par intervalle.
#[derive(Debug, Clone)]
pub struct Pacer {
    fps: u8,
    last: Option<Instant>,
}

impl Default for Pacer {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_FPS)
    }
}

impl Pacer {
    pub fn new(fps: u8) -> Self {
        Self {
            fps: fps.clamp(MIN_FPS, MAX_FPS),
            last: None,
        }
    }

    pub fn fps(&self) -> u8 {
        self.fps
    }

    pub fn set_fps(&mut self, fps: u8) {
        self.fps = fps.clamp(MIN_FPS, MAX_FPS);
    }

    pub fn interval(&self) -> Duration {
        Duration::from_micros(1_000_000 / u64::from(self.fps))
    }

    /// Vrai s'il est temps de capturer ; l'instant est alors retenu.
    pub fn due(&mut self, now: Instant) -> bool {
        match self.last {
            Some(last) if now.duration_since(last) < self.interval() => false,
            _ => {
                self.last = Some(now);
                true
            }
        }
    }

    /// Temps à attendre avant la prochaine capture.
    pub fn wait(&self, now: Instant) -> Duration {
        self.last.map_or(Duration::ZERO, |last| {
            self.interval().saturating_sub(now.duration_since(last))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_debit_baisse_sur_encombrement_et_remonte_sans_depasser_le_plafond() {
        let start = Instant::now();
        let mut rate = RateControl::new(4000);
        rate.congested(start);
        assert_eq!(rate.kbps(), 2800);
        rate.delivered(start + Duration::from_secs(1));
        assert_eq!(rate.kbps(), 2800, "pas avant deux secondes de calme");
        rate.delivered(start + Duration::from_secs(2));
        assert_eq!(rate.kbps(), 3080);
        for i in 3..40 {
            rate.delivered(start + Duration::from_secs(2 * i));
        }
        assert_eq!(rate.kbps(), 4000);
        for _ in 0..50 {
            rate.congested(start);
        }
        assert_eq!(rate.kbps(), MIN_BITRATE_KBPS);
        rate.set_max(1);
        assert_eq!(rate.max_kbps(), MIN_BITRATE_KBPS);
        rate.set_max(1_000_000);
        assert_eq!(rate.max_kbps(), MAX_BITRATE_KBPS);
    }

    #[test]
    fn la_cadence_est_plafonnee() {
        let start = Instant::now();
        let mut pacer = Pacer::new(20);
        assert_eq!(pacer.interval(), Duration::from_millis(50));
        assert!(pacer.due(start));
        assert!(!pacer.due(start + Duration::from_millis(30)));
        assert_eq!(
            pacer.wait(start + Duration::from_millis(30)),
            Duration::from_millis(20)
        );
        assert!(pacer.due(start + Duration::from_millis(50)));
        pacer.set_fps(200);
        assert_eq!(pacer.fps(), MAX_FPS);
        pacer.set_fps(0);
        assert_eq!(pacer.fps(), MIN_FPS);
    }
}
