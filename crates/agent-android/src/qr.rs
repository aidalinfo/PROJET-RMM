//! Lecture du QR code d'enrôlement dans l'application (ADR 0028).
//!
//! Java capte les images de la caméra (Camera2, `ImageReader` en `YUV_420_888`) et passe le plan
//! de luminance (Y) au cœur par JNI ; ce module y cherche les QR codes ([`rqrr`], Rust pur) et ne
//! retient que celui qui est un lien d'enrôlement valide, lu par [`parse_link`] (seule fonction qui
//! connaît le format). Les images ne sont ni conservées ni envoyées : le plan est lu pendant l'appel,
//! puis oublié.
//!
//! Le lien décodé porte le jeton d'enrôlement : il n'est jamais journalisé.

use zeroize::Zeroizing;

use crate::enroll::{EnrollError, parse_link};

/// Côté maximal d'une image analysée (une image plus grande est refusée, pas réduite : Java choisit
/// une résolution d'analyse modeste).
pub const MAX_SIDE: usize = 4096;

/// Issue de l'analyse d'une image. `Debug` montre le lien, jeton compris : réservé aux tests,
/// jamais journalisé.
#[derive(Debug, PartialEq, Eq)]
pub enum Scan {
    /// Aucun QR code lisible : continuer à scanner.
    Nothing,
    /// Un QR code lu, mais ce n'est pas un lien d'enrôlement accepté (lien https, autre version…).
    Rejected(EnrollError),
    /// Lien d'enrôlement valide, tel qu'il figure dans le QR code (sans les espaces autour).
    Link(Zeroizing<String>),
}

/// Plan de luminance refusé avant toute analyse.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlaneError {
    #[error("dimensions de l'image invalides")]
    BadSize,
    #[error("tampon de l'image trop court")]
    ShortBuffer,
}

/// Cherche un lien d'enrôlement dans un plan de luminance (`width` × `height` octets, lignes
/// espacées de `row_stride` octets, un octet par pixel).
pub fn scan_luma(
    luma: &[u8],
    width: usize,
    height: usize,
    row_stride: usize,
) -> Result<Scan, PlaneError> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || row_stride < width {
        return Err(PlaneError::BadSize);
    }
    let needed = row_stride
        .checked_mul(height - 1)
        .and_then(|rows| rows.checked_add(width))
        .ok_or(PlaneError::BadSize)?;
    if luma.len() < needed {
        return Err(PlaneError::ShortBuffer);
    }
    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| luma[y * row_stride + x]);
    let mut rejected = None;
    for grid in image.detect_grids() {
        let Ok((_, content)) = grid.decode() else {
            continue;
        };
        let content = Zeroizing::new(content);
        match parse_link(&content) {
            Ok(_) => return Ok(Scan::Link(Zeroizing::new(content.trim().to_owned()))),
            Err(error) => rejected = Some(error),
        }
    }
    Ok(rejected.map_or(Scan::Nothing, Scan::Rejected))
}

/// Préfixe de la réponse JNI pour un lien valide.
pub const ANSWER_LINK: &str = "link:";
/// Préfixe de la réponse JNI pour un QR code refusé (suivi du motif, sans le jeton).
pub const ANSWER_ERROR: &str = "error:";

/// Réponse rendue à Java : `""` (rien), `link:<lien>` ou `error:<motif>`.
pub fn answer(scan: Result<Scan, PlaneError>) -> Zeroizing<String> {
    Zeroizing::new(match scan {
        Ok(Scan::Nothing) => String::new(),
        Ok(Scan::Link(link)) => format!("{ANSWER_LINK}{}", link.as_str()),
        Ok(Scan::Rejected(error)) => format!("{ANSWER_ERROR}{error}"),
        Err(error) => {
            tracing::debug!(%error, "image ignorée");
            String::new()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01";
    /// Pixels par module.
    const SCALE: usize = 4;
    /// Zone de silence, en modules (exigée par la norme et par le détecteur).
    const QUIET: usize = 4;

    /// Plan de luminance d'un QR code de `text` (noir 0, blanc 255), avec `padding` octets en fin
    /// de chaque ligne comme le plan Y d'Android.
    fn plane(text: &str, padding: usize) -> (Vec<u8>, usize, usize, usize) {
        let code = qrcode::QrCode::new(text.as_bytes()).expect("QR code");
        let modules = code.width();
        let side = (modules + 2 * QUIET) * SCALE;
        let stride = side + padding;
        let mut luma = vec![0x5a; stride * side];
        for y in 0..side {
            for x in 0..side {
                let (mx, my) = (x / SCALE, y / SCALE);
                let dark = (QUIET..QUIET + modules).contains(&mx)
                    && (QUIET..QUIET + modules).contains(&my)
                    && code[(mx - QUIET, my - QUIET)] == qrcode::Color::Dark;
                luma[y * stride + x] = if dark { 0 } else { 255 };
            }
        }
        (luma, side, side, stride)
    }

    fn scan(text: &str, padding: usize) -> Scan {
        let (luma, width, height, stride) = plane(text, padding);
        scan_luma(&luma, width, height, stride).expect("plan valide")
    }

    #[test]
    fn reads_an_enrollment_link() {
        let link =
            format!("rmm-enroll:v1?url=wss://rmm.example.fr:8443/agent&fp={FP}&token=Ab-12_x");
        let Scan::Link(read) = scan(&link, 0) else {
            panic!("lien attendu");
        };
        assert_eq!(read.as_str(), link);
        assert!(parse_link(&read).is_ok());
    }

    #[test]
    fn reads_an_encoded_link_with_padded_rows() {
        // Plan Y d'Android : lignes plus longues que l'image ; valeurs encodées en pourcentage.
        let link = format!("rmm-enroll:v1?url=wss%3A%2F%2Fh%2Fagent&fp={FP}&token=a+b%2Fc");
        let Scan::Link(read) = scan(&link, 24) else {
            panic!("lien attendu");
        };
        let enrollment = parse_link(&read).expect("lien");
        assert_eq!(enrollment.server_url, "wss://h/agent");
        assert_eq!(enrollment.token.expose(), "a+b/c");
    }

    #[test]
    fn rejects_a_web_link() {
        assert_eq!(
            scan("https://rmm.example.fr/android", 0),
            Scan::Rejected(EnrollError::NotALink)
        );
    }

    #[test]
    fn rejects_an_unknown_link_version() {
        let link = format!("rmm-enroll:v2?url=wss://h&fp={FP}&token=t");
        assert_eq!(
            scan(&link, 0),
            Scan::Rejected(EnrollError::UnsupportedVersion("v2".into()))
        );
    }

    #[test]
    fn rejects_an_invalid_enrollment_link() {
        let link = "rmm-enroll:v1?url=ws://h&fp=00&token=t";
        assert!(matches!(scan(link, 0), Scan::Rejected(_)));
    }

    #[test]
    fn finds_nothing_in_a_blank_image() {
        let luma = vec![255; 320 * 240];
        assert_eq!(scan_luma(&luma, 320, 240, 320), Ok(Scan::Nothing));
    }

    #[test]
    fn refuses_inconsistent_planes() {
        let luma = vec![255; 100];
        assert_eq!(scan_luma(&luma, 0, 10, 10), Err(PlaneError::BadSize));
        assert_eq!(scan_luma(&luma, 10, 10, 9), Err(PlaneError::BadSize));
        assert_eq!(scan_luma(&luma, 5000, 1, 5000), Err(PlaneError::BadSize));
        assert_eq!(scan_luma(&luma, 10, 11, 10), Err(PlaneError::ShortBuffer));
        // Dernière ligne sans son remplissage : accepté, comme le plan Y d'Android.
        let luma = vec![255; 12 * 9 + 10];
        assert_eq!(scan_luma(&luma, 10, 10, 12), Ok(Scan::Nothing));
    }

    #[test]
    fn answers_java_without_ambiguity() {
        assert_eq!(answer(Ok(Scan::Nothing)).as_str(), "");
        assert_eq!(answer(Err(PlaneError::ShortBuffer)).as_str(), "");
        assert_eq!(
            answer(Ok(Scan::Link(Zeroizing::new("rmm-enroll:v1?x".into())))).as_str(),
            "link:rmm-enroll:v1?x"
        );
        assert_eq!(
            answer(Ok(Scan::Rejected(EnrollError::NotALink))).as_str(),
            "error:ce n'est pas un lien d'enrôlement (rmm-enroll:v1?…)"
        );
    }
}
