//! Charge CPU du processus assistant (capture, conversion, encodage), en pour mille de la capacité
//! totale du poste (comme le gestionnaire des tâches) : la mesure du lot 4 critère 4 (un ou deux
//! spectateurs, même charge).

use std::time::Instant;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

fn ticks(time: &FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Temps CPU consommé par le processus (noyau et utilisateur), en unités de 100 ns.
fn process_cpu() -> Option<u64> {
    let (mut creation, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY : pseudo-handle du processus courant ; sorties locales.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    Some(ticks(&kernel) + ticks(&user))
}

/// Compteur de charge entre deux appels.
pub(crate) struct CpuMeter {
    wall: Instant,
    cpu: u64,
    cores: u64,
}

impl CpuMeter {
    pub(crate) fn new() -> Self {
        Self {
            wall: Instant::now(),
            cpu: process_cpu().unwrap_or(0),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get() as u64),
        }
    }

    /// Charge depuis l'appel précédent, en pour mille.
    pub(crate) fn permille(&mut self) -> u32 {
        let now = Instant::now();
        let cpu = process_cpu().unwrap_or(self.cpu);
        let wall = now.duration_since(self.wall).as_nanos() as u64 / 100;
        let used = cpu.saturating_sub(self.cpu);
        self.wall = now;
        self.cpu = cpu;
        if wall == 0 {
            return 0;
        }
        u32::try_from(used * 1000 / (wall * self.cores)).unwrap_or(u32::MAX)
    }
}
