//! Lecture minimale d'un flux H.264 Annex B (codes de début `00 00 01`) : types d'unités NAL, pour
//! savoir si une image encodée est une image clé (IDR) décodable seule. Portable.

/// Types des unités NAL du flux.
pub fn nal_types(data: &[u8]) -> Vec<u8> {
    let mut types = Vec::new();
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            types.push(data[i + 3] & 0x1F);
            i += 3;
        } else {
            i += 1;
        }
    }
    types
}

/// Vrai si le flux contient une image IDR (type 5).
pub fn contains_idr(data: &[u8]) -> bool {
    nal_types(data).contains(&5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_types_nal_sont_lus_et_l_image_cle_reconnue() {
        let key = [
            0, 0, 0, 1, 0x67, 0x42, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 0x88,
        ];
        assert_eq!(nal_types(&key), vec![7, 8, 5]);
        assert!(contains_idr(&key));
        let delta = [0, 0, 0, 1, 0x41, 0x9A];
        assert_eq!(nal_types(&delta), vec![1]);
        assert!(!contains_idr(&delta));
        assert!(nal_types(&[0, 0, 1]).is_empty());
    }
}
