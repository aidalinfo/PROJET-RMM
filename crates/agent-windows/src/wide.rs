//! Chaînes UTF-16 des API Win32 (`W`), portables.

/// Chaîne terminée par un zéro, pour un paramètre `PCWSTR`.
pub(crate) fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Texte jusqu'au premier zéro (ou jusqu'au bout), les séquences invalides remplacées par U+FFFD.
pub(crate) fn from_wide(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Valeur de registre `REG_SZ`/`REG_EXPAND_SZ` en octets (petit-boutiste, terminée ou non par des
/// zéros) vers texte ; `None` si la longueur est impaire.
pub(crate) fn from_registry_bytes(bytes: &[u8]) -> Option<String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    Some(from_wide(&units))
}

/// Liste de chaînes séparées par des zéros et terminée par un double zéro (format de
/// `GetLogicalDriveStringsW`).
pub(crate) fn split_multi(units: &[u16]) -> Vec<String> {
    units
        .split(|&unit| unit == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_aller_retour_utf16_garde_les_accents() {
        let wide = to_wide("Système é€");
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(from_wide(&wide), "Système é€");
        assert_eq!(from_wide(&[0x41, 0x42]), "AB");
    }

    #[test]
    fn une_valeur_de_registre_est_decodee_sans_ses_zeros() {
        let mut bytes: Vec<u8> = "24H2".encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        assert_eq!(from_registry_bytes(&bytes).as_deref(), Some("24H2"));
        assert_eq!(from_registry_bytes(&[0x41]), None);
        assert_eq!(from_registry_bytes(&[]).as_deref(), Some(""));
    }

    #[test]
    fn une_liste_multiple_est_decoupee() {
        let units: Vec<u16> = "C:\\\0D:\\\0\0".encode_utf16().collect();
        assert_eq!(split_multi(&units), vec!["C:\\", "D:\\"]);
    }
}
