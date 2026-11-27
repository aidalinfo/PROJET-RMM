//! Matériel : fabricant, modèle et numéro de série (DMI, ou arbre des périphériques sur ARM),
//! processeur et mémoire.
//!
//! `/sys/class/dmi/id/product_serial` n'est lisible que par root : le service le lit, un test lancé
//! sous un compte ordinaire non.

use std::collections::BTreeSet;

use rmm_protocol::inventory::HardwareInfo;

use super::read_trimmed;

/// Valeurs de remplissage des micrologiciels, qui ne disent rien du poste.
const PLACEHOLDERS: &[&str] = &[
    "to be filled by o.e.m.",
    "to be filled by oem",
    "default string",
    "not specified",
    "not applicable",
    "system product name",
    "system manufacturer",
    "system serial number",
    "none",
    "n/a",
    "0",
    "0123456789",
];

pub fn collect() -> Option<HardwareInfo> {
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .map(|text| parse_cpuinfo(&text))?;
    let memory_bytes = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| parse_mem_total(&text))
        .unwrap_or_default();
    let dmi = |name: &str| meaningful(read_trimmed(&format!("/sys/class/dmi/id/{name}")));
    let device_tree = |name: &str| meaningful(read_trimmed(&format!("/proc/device-tree/{name}")));
    let threads = if cpu.threads > 0 {
        cpu.threads
    } else {
        std::thread::available_parallelism()
            .map(|n| u32::try_from(n.get()).unwrap_or(u32::MAX))
            .unwrap_or(1)
    };
    Some(HardwareInfo {
        manufacturer: dmi("sys_vendor"),
        model: dmi("product_name").or_else(|| device_tree("model")),
        serial_number: dmi("product_serial").or_else(|| device_tree("serial-number")),
        cpu_model: cpu.model,
        cpu_cores: cpu.cores.clamp(1, threads),
        cpu_threads: threads,
        memory_bytes,
    })
}

fn meaningful(value: Option<String>) -> Option<String> {
    value.filter(|text| !PLACEHOLDERS.contains(&text.to_ascii_lowercase().as_str()))
}

/// Ce que dit `/proc/cpuinfo`.
#[derive(Debug, PartialEq, Eq)]
pub struct CpuInfo {
    pub model: String,
    /// Cœurs physiques : couples (`physical id`, `core id`) distincts, sinon les fils.
    pub cores: u32,
    /// Processeurs logiques (entrées `processor`).
    pub threads: u32,
}

pub fn parse_cpuinfo(text: &str) -> CpuInfo {
    let mut threads = 0u32;
    let mut model = None;
    let mut fallback_model = None;
    let mut implementer = None;
    let mut part = None;
    let mut cores = BTreeSet::new();
    let mut physical_id = None;
    for line in text.lines().chain(std::iter::once("")) {
        if line.trim().is_empty() {
            physical_id = None;
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "processor" => threads += 1,
            "model name" if model.is_none() && !value.is_empty() => model = Some(value.to_owned()),
            // Raspberry Pi et autres cartes ARM.
            "Model" | "Hardware" if fallback_model.is_none() && !value.is_empty() => {
                fallback_model = Some(value.to_owned());
            }
            "CPU implementer" if implementer.is_none() => implementer = Some(value.to_owned()),
            "CPU part" if part.is_none() => part = Some(value.to_owned()),
            "physical id" => physical_id = Some(value.to_owned()),
            "core id" => {
                cores.insert((physical_id.clone().unwrap_or_default(), value.to_owned()));
            }
            _ => {}
        }
    }
    let model = model
        .or(fallback_model)
        .unwrap_or_else(|| match (implementer, part) {
            (Some(implementer), Some(part)) => {
                format!(
                    "{} (implémenteur {implementer}, modèle {part})",
                    std::env::consts::ARCH
                )
            }
            _ => std::env::consts::ARCH.to_owned(),
        });
    let cores = if cores.is_empty() {
        threads
    } else {
        u32::try_from(cores.len()).unwrap_or(u32::MAX)
    };
    CpuInfo {
        model,
        cores,
        threads,
    }
}

/// `MemTotal` de `/proc/meminfo`, en octets.
pub fn parse_mem_total(text: &str) -> Option<u64> {
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let kib: u64 = line.trim().trim_end_matches("kB").trim().parse().ok()?;
    kib.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    const X86: &str = "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Intel(R) Xeon(R) \
        CPU E5-2680 v4 @ 2.40GHz\nphysical id\t: 0\ncore id\t\t: 0\n\nprocessor\t: 1\nmodel name\t: \
        Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz\nphysical id\t: 0\ncore id\t\t: 0\n\nprocessor\t: \
        2\nphysical id\t: 0\ncore id\t\t: 1\n\nprocessor\t: 3\nphysical id\t: 0\ncore id\t\t: 1\n";

    #[test]
    fn un_processeur_x86_avec_hyperthreading() {
        assert_eq!(
            parse_cpuinfo(X86),
            CpuInfo {
                model: "Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz".into(),
                cores: 2,
                threads: 4,
            }
        );
    }

    #[test]
    fn un_processeur_arm_sans_nom_de_modele() {
        let text = "processor\t: 0\nBogoMIPS\t: 243.75\nCPU implementer\t: 0x41\nCPU part\t: \
                    0xd0c\n\nprocessor\t: 1\nCPU implementer\t: 0x41\nCPU part\t: 0xd0c\n";
        let cpu = parse_cpuinfo(text);
        assert_eq!(cpu.threads, 2);
        assert_eq!(cpu.cores, 2);
        assert!(
            cpu.model.contains("0x41") && cpu.model.contains("0xd0c"),
            "{}",
            cpu.model
        );
        let pi = parse_cpuinfo("processor\t: 0\n\nModel\t\t: Raspberry Pi 4 Model B Rev 1.4\n");
        assert_eq!(pi.model, "Raspberry Pi 4 Model B Rev 1.4");
    }

    #[test]
    fn la_memoire_totale_est_lue_en_kio() {
        let text = "MemTotal:       16314884 kB\nMemFree:         1234 kB\n";
        assert_eq!(parse_mem_total(text), Some(16_314_884 * 1024));
        assert_eq!(parse_mem_total("MemFree: 1 kB\n"), None);
    }

    #[test]
    fn les_valeurs_de_remplissage_sont_ecartees() {
        assert_eq!(meaningful(Some("To Be Filled By O.E.M.".into())), None);
        assert_eq!(meaningful(Some("Default string".into())), None);
        assert_eq!(
            meaningful(Some("PowerEdge R640".into())).as_deref(),
            Some("PowerEdge R640")
        );
    }
}
