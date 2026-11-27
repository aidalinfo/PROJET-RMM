//! Table SMBIOS brute rendue par `GetSystemFirmwareTable('RSMB', 0, …)` : structure
//! `RawSMBIOSData` (en-tête de 8 octets : méthode d'appel, version majeure, mineure, révision DMI,
//! longueur u32), suivie des structures SMBIOS.
//!
//! Chaque structure : type (u8), longueur de la partie formatée (u8), handle (u16), partie
//! formatée, puis une suite de chaînes terminées par un zéro, close par un double zéro. Un champ
//! chaîne de la partie formatée est un index (à partir de 1) dans cette suite ; 0 = absent.

/// Fabricant, modèle et numéro de série du système (structure de type 1, « System Information »).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemInfo {
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
}

const RAW_HEADER: usize = 8;
const SYSTEM_INFORMATION: u8 = 1;
const END_OF_TABLE: u8 = 127;
const MANUFACTURER_OFFSET: usize = 0x04;
const PRODUCT_OFFSET: usize = 0x05;
const SERIAL_OFFSET: usize = 0x07;

/// Valeurs laissées par défaut par les fabricants : équivalent à « absent ».
const PLACEHOLDERS: &[&str] = &[
    "to be filled by o.e.m.",
    "default string",
    "system serial number",
    "system manufacturer",
    "system product name",
    "not specified",
    "not applicable",
    "none",
    "n/a",
    "0",
    "0123456789",
];

/// Lit la structure de type 1 d'une table `RawSMBIOSData`.
pub fn system_info(raw: &[u8]) -> Option<SystemInfo> {
    let declared = u32::from_le_bytes(raw.get(4..8)?.try_into().ok()?) as usize;
    let end = RAW_HEADER.checked_add(declared)?.min(raw.len());
    let table = raw.get(RAW_HEADER..end)?;
    let mut offset = 0usize;
    while offset + 4 <= table.len() {
        let kind = table[offset];
        let length = usize::from(table[offset + 1]);
        if length < 4 {
            return None;
        }
        let formatted = table.get(offset..offset + length)?;
        let strings_start = offset + length;
        let strings_end = find_double_nul(table, strings_start)?;
        let strings = &table[strings_start..strings_end];
        if kind == SYSTEM_INFORMATION {
            let field = |at: usize| {
                formatted
                    .get(at)
                    .and_then(|&index| string_at(strings, index))
                    .and_then(clean)
            };
            return Some(SystemInfo {
                manufacturer: field(MANUFACTURER_OFFSET),
                product: field(PRODUCT_OFFSET),
                serial_number: field(SERIAL_OFFSET),
            });
        }
        if kind == END_OF_TABLE {
            return None;
        }
        offset = strings_end + 2;
    }
    None
}

/// Position du double zéro qui clôt la suite de chaînes commencée à `start`.
fn find_double_nul(table: &[u8], start: usize) -> Option<usize> {
    (start..table.len().saturating_sub(1)).find(|&i| table[i] == 0 && table[i + 1] == 0)
}

/// Chaîne n° `index` (à partir de 1) de la suite.
fn string_at(strings: &[u8], index: u8) -> Option<String> {
    if index == 0 {
        return None;
    }
    strings
        .split(|&byte| byte == 0)
        .nth(usize::from(index) - 1)
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
}

fn clean(value: String) -> Option<String> {
    let trimmed = value.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty() || PLACEHOLDERS.contains(&lower.as_str()) {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn structure(kind: u8, formatted_tail: &[u8], strings: &[&str]) -> Vec<u8> {
        let mut bytes = vec![kind, (4 + formatted_tail.len()) as u8, 0x00, 0x01];
        bytes.extend_from_slice(formatted_tail);
        if strings.is_empty() {
            bytes.extend_from_slice(&[0, 0]);
        } else {
            for s in strings {
                bytes.extend_from_slice(s.as_bytes());
                bytes.push(0);
            }
            bytes.push(0);
        }
        bytes
    }

    fn raw_table(structures: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = structures.concat();
        let mut raw = vec![0, 3, 4, 0];
        raw.extend_from_slice(&(body.len() as u32).to_le_bytes());
        raw.extend_from_slice(&body);
        raw
    }

    #[test]
    fn le_fabricant_le_modele_et_le_numero_de_serie_sont_lus() {
        // Type 0 (BIOS) avant le type 1, comme sur un vrai poste.
        let bios = structure(0, &[1, 2, 0, 0], &["LENOVO", "N3HET80W"]);
        // Type 1 : fabricant = 1, produit = 2, version = 3, série = 4.
        let system = structure(
            1,
            &[1, 2, 3, 4],
            &["LENOVO", "20XW0055FR", "ThinkPad", "PF3ABCDE"],
        );
        let end = structure(127, &[], &[]);
        let info = system_info(&raw_table(&[bios, system, end])).expect("type 1");
        assert_eq!(info.manufacturer.as_deref(), Some("LENOVO"));
        assert_eq!(info.product.as_deref(), Some("20XW0055FR"));
        assert_eq!(info.serial_number.as_deref(), Some("PF3ABCDE"));
    }

    #[test]
    fn les_valeurs_par_defaut_des_fabricants_valent_absence() {
        let system = structure(
            1,
            &[1, 2, 0, 3],
            &[
                "Microsoft Corporation",
                "Virtual Machine",
                " To Be Filled By O.E.M. ",
            ],
        );
        let info = system_info(&raw_table(&[system])).expect("type 1");
        assert_eq!(info.manufacturer.as_deref(), Some("Microsoft Corporation"));
        assert_eq!(info.product.as_deref(), Some("Virtual Machine"));
        assert_eq!(info.serial_number, None);
    }

    #[test]
    fn une_table_abimee_ne_fait_pas_paniquer() {
        assert_eq!(system_info(&[]), None);
        assert_eq!(system_info(&[0, 3, 4, 0, 200, 0, 0, 0, 1, 2]), None);
        let end_only = raw_table(&[structure(127, &[], &[])]);
        assert_eq!(system_info(&end_only), None);
        let mut bad_length = raw_table(&[structure(1, &[1, 2, 0, 3], &["a", "b", "c"])]);
        bad_length[9] = 2;
        assert_eq!(system_info(&bad_length), None);
    }
}
