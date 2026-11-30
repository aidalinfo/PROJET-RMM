//! Charge CPU du processus assistant, en pour mille d'un cœur, entre deux relevés
//! (`getrusage(RUSAGE_SELF)` : pas de `/proc` sous macOS).

use std::time::{Duration, Instant};

use nix::sys::resource::{UsageWho, getrusage};
use nix::sys::time::TimeValLike;

/// Temps CPU consommé par le processus (utilisateur + système).
pub fn process_cpu_time() -> Option<Duration> {
    let usage = getrusage(UsageWho::RUSAGE_SELF).ok()?;
    let micros = usage
        .user_time()
        .num_microseconds()
        .checked_add(usage.system_time().num_microseconds())?;
    Some(Duration::from_micros(u64::try_from(micros).ok()?))
}

/// Charge en pour mille d'un cœur : `used` de temps CPU pendant `elapsed`.
pub fn permille(used: Duration, elapsed: Duration) -> u32 {
    if elapsed.is_zero() {
        return 0;
    }
    (used.as_secs_f64() / elapsed.as_secs_f64() * 1000.0)
        .round()
        .clamp(0.0, f64::from(u32::MAX)) as u32
}

/// Mesure entre deux appels.
#[derive(Debug, Default)]
pub struct CpuMeter {
    last: Option<(Instant, Duration)>,
}

impl CpuMeter {
    pub fn permille(&mut self) -> u32 {
        let Some(cpu) = process_cpu_time() else {
            return 0;
        };
        let now = Instant::now();
        match self.last.replace((now, cpu)) {
            Some((at, before)) => permille(cpu.saturating_sub(before), now.duration_since(at)),
            None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_charge_se_calcule_en_pour_mille() {
        assert_eq!(
            permille(Duration::from_millis(250), Duration::from_secs(1)),
            250
        );
        assert_eq!(
            permille(Duration::from_secs(2), Duration::from_secs(1)),
            2000
        );
        assert_eq!(permille(Duration::from_secs(1), Duration::ZERO), 0);
    }

    #[test]
    fn le_temps_cpu_du_processus_se_lit() {
        assert!(process_cpu_time().is_some());
        let mut meter = CpuMeter::default();
        assert_eq!(meter.permille(), 0, "premier relevé");
        // Un peu de calcul, puis une mesure bornée.
        let mut sum = 0u64;
        for i in 0..200_000u64 {
            sum = sum.wrapping_add(i * i);
        }
        assert!(sum > 0);
        assert!(meter.permille() <= 64_000);
    }
}
