//! Période de validité d'un certificat X.509 (DER), pour l'écran « Serveur » de la console.
//!
//! Lecture minimale, sans dépendance : `Certificate ::= SEQUENCE { tbsCertificate, … }`, puis dans
//! `tbsCertificate` : version `[0]` facultative, numéro de série, algorithme de signature, émetteur,
//! puis `Validity ::= SEQUENCE { notBefore Time, notAfter Time }` (RFC 5280 §4.1). `Time` est un
//! `UTCTime` (`AAMMJJhhmmssZ`, années 1950 à 2049) ou un `GeneralizedTime` (`AAAAMMJJhhmmssZ`) ;
//! seule la forme en UTC (`Z`) est acceptée, comme l'exige la RFC. Tout écart rend `None` : la
//! console affiche alors « inconnue », jamais une date fausse.

use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};

/// Début et fin de validité d'un certificat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Validity {
    pub not_before: OffsetDateTime,
    pub not_after: OffsetDateTime,
}

const SEQUENCE: u8 = 0x30;
const INTEGER: u8 = 0x02;
const CONTEXT_0: u8 = 0xA0;
const UTC_TIME: u8 = 0x17;
const GENERALIZED_TIME: u8 = 0x18;

/// Validité du certificat `der` (feuille), ou `None` s'il ne se lit pas.
pub fn certificate_validity(der: &[u8]) -> Option<Validity> {
    let (certificate, _) = expect(der, SEQUENCE)?;
    let (mut tbs, _) = expect(certificate, SEQUENCE)?;
    if tbs.first() == Some(&CONTEXT_0) {
        (_, tbs) = expect(tbs, CONTEXT_0)?;
    }
    let (_, rest) = expect(tbs, INTEGER)?;
    let (_, rest) = expect(rest, SEQUENCE)?; // algorithme de signature
    let (_, rest) = expect(rest, SEQUENCE)?; // émetteur
    let (validity, _) = expect(rest, SEQUENCE)?;
    let (not_before, rest) = read_time(validity)?;
    let (not_after, _) = read_time(rest)?;
    Some(Validity {
        not_before,
        not_after,
    })
}

/// Élément de type `tag` en tête de `input` : `(contenu, suite)`.
fn expect(input: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (found, content, rest) = read_tlv(input)?;
    (found == tag).then_some((content, rest))
}

/// Un élément DER : `(étiquette, contenu, suite)`. Longueur courte ou longue sur 1 à 4 octets.
fn read_tlv(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let len = if first < 0x80 {
        usize::from(first)
    } else {
        let count = usize::from(first & 0x7f);
        if !(1..=4).contains(&count) || rest.len() < count {
            return None;
        }
        let (bytes, after) = rest.split_at(count);
        rest = after;
        bytes.iter().try_fold(0usize, |acc, &b| {
            acc.checked_mul(256)?.checked_add(usize::from(b))
        })?
    };
    if rest.len() < len {
        return None;
    }
    let (content, rest) = rest.split_at(len);
    Some((tag, content, rest))
}

fn read_time(input: &[u8]) -> Option<(OffsetDateTime, &[u8])> {
    let (tag, content, rest) = read_tlv(input)?;
    let text = std::str::from_utf8(content).ok()?;
    let digits = text.strip_suffix('Z')?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (year, digits) = match (tag, digits.len()) {
        (UTC_TIME, 12) => {
            let yy: i32 = digits.get(..2)?.parse().ok()?;
            (
                if yy >= 50 { 1900 + yy } else { 2000 + yy },
                digits.get(2..)?,
            )
        }
        (GENERALIZED_TIME, 14) => (digits.get(..4)?.parse().ok()?, digits.get(4..)?),
        _ => return None,
    };
    let field = |i: usize| -> Option<u8> { digits.get(i..i + 2)?.parse().ok() };
    let date = Date::from_calendar_date(year, Month::try_from(field(0)?).ok()?, field(2)?).ok()?;
    let time = Time::from_hms(field(4)?, field(6)?, field(8)?).ok()?;
    Some((PrimitiveDateTime::new(date, time).assume_utc(), rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: u8, day: u8, h: u8, m: u8, s: u8) -> OffsetDateTime {
        let date = Date::from_calendar_date(year, Month::try_from(month).expect("mois"), day)
            .expect("date");
        PrimitiveDateTime::new(date, Time::from_hms(h, m, s).expect("heure")).assume_utc()
    }

    fn certificate(not_before: OffsetDateTime, not_after: OffsetDateTime) -> Vec<u8> {
        let key = rcgen::KeyPair::generate().expect("clé");
        let mut params =
            rcgen::CertificateParams::new(vec!["agents.example".to_owned()]).expect("paramètres");
        params.not_before = not_before;
        params.not_after = not_after;
        params.self_signed(&key).expect("certificat").der().to_vec()
    }

    #[test]
    fn la_validite_d_un_certificat_se_lit_en_utctime_et_en_generalizedtime() {
        // 2049 : UTCTime ; 2051 : GeneralizedTime (RFC 5280 §4.1.2.5).
        for (before, after) in [
            (at(2026, 1, 2, 3, 4, 5), at(2049, 12, 31, 23, 59, 59)),
            (at(1999, 6, 30, 0, 0, 0), at(2051, 2, 28, 12, 0, 1)),
        ] {
            let validity = certificate_validity(&certificate(before, after)).expect("validité");
            assert_eq!(validity.not_before, before);
            assert_eq!(validity.not_after, after);
        }
    }

    #[test]
    fn le_certificat_genere_par_defaut_court_tres_loin() {
        // rcgen sans dates : validité par défaut jusqu'en 4096 (certificat auto-généré du serveur).
        let key = rcgen::KeyPair::generate().expect("clé");
        let params = rcgen::CertificateParams::new(vec!["x".to_owned()]).expect("paramètres");
        let der = params.self_signed(&key).expect("certificat").der().to_vec();
        let validity = certificate_validity(&der).expect("validité");
        assert!(validity.not_after.year() >= 4000, "{validity:?}");
        assert!(validity.not_before < validity.not_after);
    }

    #[test]
    fn un_contenu_illisible_ou_tronque_ne_donne_aucune_date() {
        let der = certificate(at(2026, 1, 1, 0, 0, 0), at(2027, 1, 1, 0, 0, 0));
        assert_eq!(certificate_validity(&[]), None);
        assert_eq!(certificate_validity(b"pas un certificat"), None);
        for cut in [1, 10, der.len() / 2, der.len() - 1] {
            assert_eq!(
                certificate_validity(der.get(..cut).expect("coupe")),
                None,
                "{cut}"
            );
        }
        // Longueur annoncée démesurée.
        assert_eq!(
            certificate_validity(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff]),
            None
        );
    }

    #[test]
    fn une_heure_hors_utc_ou_mal_formee_est_refusee() {
        let time = |tag: u8, text: &str| {
            let mut out = vec![tag, u8::try_from(text.len()).expect("longueur")];
            out.extend_from_slice(text.as_bytes());
            read_time(&out).map(|(t, _)| t)
        };
        assert_eq!(
            time(UTC_TIME, "491231235959Z"),
            Some(at(2049, 12, 31, 23, 59, 59))
        );
        assert_eq!(
            time(UTC_TIME, "500101000000Z"),
            Some(at(1950, 1, 1, 0, 0, 0))
        );
        assert_eq!(time(UTC_TIME, "491231235959+0100"), None);
        assert_eq!(time(UTC_TIME, "4912312359Z"), None);
        assert_eq!(time(GENERALIZED_TIME, "20261301000000Z"), None);
        assert_eq!(time(GENERALIZED_TIME, "2026010100000aZ"), None);
        assert_eq!(time(UTC_TIME, "20260101000000Z"), None);
    }
}
