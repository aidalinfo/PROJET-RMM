//! Matériel : `sysctl` (processeur, cœurs, mémoire, démarrage) et
//! `system_profiler SPHardwareDataType -json` (nom commercial, identifiant de modèle, n° de série).
//!
//! `sysctl <clé>…` écrit une ligne `clé: valeur` par clé :
//!
//! ```text
//! hw.model: Mac17,4
//! machdep.cpu.brand_string: Apple M5
//! hw.physicalcpu: 10
//! hw.logicalcpu: 10
//! hw.memsize: 17179869184
//! kern.boottime: { sec = 1795455593, usec = 326768 } Mon Nov 23 18:39:53 2026
//! ```
//!
//! `system_profiler` est la seule source sans privilège particulier du numéro de série ; sa sortie
//! JSON est stable depuis macOS 10.15 (clés `machine_name`, `machine_model`, `serial_number`, puis
//! `chip_type` sur Apple Silicon ou `cpu_type` sur Intel).

use std::collections::BTreeMap;

use rmm_protocol::inventory::HardwareInfo;
use serde::Deserialize;
use time::OffsetDateTime;

/// Clés demandées à `sysctl`.
pub const SYSCTL_KEYS: &[&str] = &[
    "hw.model",
    "machdep.cpu.brand_string",
    "hw.physicalcpu",
    "hw.logicalcpu",
    "hw.memsize",
    "kern.boottime",
];

/// Fabricant de tout Mac.
const MANUFACTURER: &str = "Apple Inc.";

/// Lit la sortie de `sysctl` (`clé: valeur` par ligne).
pub fn parse_sysctl(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| line.split_once(": "))
        .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
        .filter(|(key, value)| !key.is_empty() && !value.is_empty())
        .collect()
}

/// `kern.boottime` : `{ sec = 1795455593, usec = 326768 } Mon Nov 23 18:39:53 2026`.
pub fn parse_boot_time(value: &str) -> Option<OffsetDateTime> {
    let seconds = value
        .split_once("sec =")?
        .1
        .split([',', '}'])
        .next()?
        .trim()
        .parse::<i64>()
        .ok()?;
    OffsetDateTime::from_unix_timestamp(seconds).ok()
}

/// Ce que `system_profiler SPHardwareDataType -json` dit du matériel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct HardwareProfile {
    /// Nom commercial : `MacBook Air`.
    #[serde(default)]
    pub machine_name: Option<String>,
    /// Identifiant de modèle : `Mac17,4`.
    #[serde(default)]
    pub machine_model: Option<String>,
    #[serde(default)]
    pub serial_number: Option<String>,
    /// Puce Apple Silicon : `Apple M5`.
    #[serde(default)]
    pub chip_type: Option<String>,
    /// Processeur Intel : `Quad-Core Intel Core i5`.
    #[serde(default)]
    pub cpu_type: Option<String>,
}

#[derive(Deserialize)]
struct Report {
    #[serde(rename = "SPHardwareDataType", default)]
    hardware: Vec<HardwareProfile>,
}

/// Lit la sortie JSON de `system_profiler SPHardwareDataType -json`.
pub fn parse_hardware_profile(json: &str) -> Option<HardwareProfile> {
    match serde_json::from_str::<Report>(json) {
        Ok(report) => report.hardware.into_iter().next(),
        Err(error) => {
            tracing::warn!(%error, "sortie de system_profiler illisible");
            None
        }
    }
}

fn non_empty(value: Option<&String>) -> Option<String> {
    value
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Assemble la rubrique matériel. `None` si le processeur ou la mémoire sont inconnus.
pub fn assemble(
    sysctl: &BTreeMap<String, String>,
    profile: Option<&HardwareProfile>,
) -> Option<HardwareInfo> {
    let number = |key: &str| sysctl.get(key).and_then(|value| value.parse::<u64>().ok());
    let memory_bytes = number("hw.memsize")?;
    let cpu_threads = u32::try_from(number("hw.logicalcpu")?).ok()?;
    let cpu_cores = number("hw.physicalcpu")
        .and_then(|cores| u32::try_from(cores).ok())
        .unwrap_or(cpu_threads);
    let cpu_model = non_empty(sysctl.get("machdep.cpu.brand_string"))
        .or_else(|| profile.and_then(|p| non_empty(p.chip_type.as_ref())))
        .or_else(|| profile.and_then(|p| non_empty(p.cpu_type.as_ref())))
        .unwrap_or_default();
    let identifier = profile
        .and_then(|p| non_empty(p.machine_model.as_ref()))
        .or_else(|| non_empty(sysctl.get("hw.model")));
    let model = match (
        profile.and_then(|p| non_empty(p.machine_name.as_ref())),
        identifier,
    ) {
        (Some(name), Some(identifier)) => Some(format!("{name} ({identifier})")),
        (name, identifier) => name.or(identifier),
    };
    Some(HardwareInfo {
        manufacturer: Some(MANUFACTURER.to_owned()),
        model,
        serial_number: profile.and_then(|p| non_empty(p.serial_number.as_ref())),
        cpu_model,
        cpu_cores,
        cpu_threads,
        memory_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{FIXTURES}/{name}")).expect("sortie de référence")
    }

    #[test]
    fn la_sortie_reelle_de_sysctl_est_lue() {
        let values = parse_sysctl(&fixture("sysctl.txt"));
        assert_eq!(values["hw.model"], "Mac17,4");
        assert_eq!(values["machdep.cpu.brand_string"], "Apple M5");
        assert_eq!(values["hw.memsize"], "17179869184");
        let boot = parse_boot_time(&values["kern.boottime"]).expect("démarrage");
        assert_eq!(boot.unix_timestamp(), 1_795_455_593);
        assert_eq!(parse_boot_time("illisible"), None);
    }

    #[test]
    fn un_mac_apple_silicon_est_decrit() {
        let sysctl = parse_sysctl(&fixture("sysctl.txt"));
        let profile =
            parse_hardware_profile(&fixture("system-profiler-hardware.json")).expect("profil");
        assert_eq!(profile.chip_type.as_deref(), Some("Apple M5"));
        let hardware = assemble(&sysctl, Some(&profile)).expect("matériel");
        assert_eq!(
            hardware,
            HardwareInfo {
                manufacturer: Some("Apple Inc.".into()),
                model: Some("MacBook Air (Mac17,4)".into()),
                serial_number: Some("C02TEST0XYZ".into()),
                cpu_model: "Apple M5".into(),
                cpu_cores: 10,
                cpu_threads: 10,
                memory_bytes: 17_179_869_184,
            }
        );
    }

    #[test]
    fn un_mac_intel_est_decrit() {
        let sysctl = parse_sysctl(&fixture("sysctl-intel.txt"));
        let profile = parse_hardware_profile(&fixture("system-profiler-hardware-intel.json"))
            .expect("profil");
        let hardware = assemble(&sysctl, Some(&profile)).expect("matériel");
        assert_eq!(
            hardware.model.as_deref(),
            Some("MacBook Pro (MacBookPro16,2)")
        );
        assert_eq!(
            hardware.cpu_model,
            "Intel(R) Core(TM) i5-1038NG7 CPU @ 2.00GHz"
        );
        assert_eq!((hardware.cpu_cores, hardware.cpu_threads), (4, 8));
    }

    #[test]
    fn sans_system_profiler_le_modele_vient_de_sysctl() {
        let sysctl = parse_sysctl(&fixture("sysctl.txt"));
        let hardware = assemble(&sysctl, None).expect("matériel");
        assert_eq!(hardware.model.as_deref(), Some("Mac17,4"));
        assert_eq!(hardware.serial_number, None);
        assert_eq!(parse_hardware_profile("pas du json"), None);
        assert_eq!(assemble(&BTreeMap::new(), None), None);
    }
}
