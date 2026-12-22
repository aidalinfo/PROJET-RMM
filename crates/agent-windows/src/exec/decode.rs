//! Sortie d'un script ramenée en UTF-8 avant d'être confiée à l'agent (#340).
//!
//! `cmd` est passé en UTF-8 (`chcp 65001`), mais des programmes en mode console (`ping`)
//! écrivent quand même dans la page de code du poste quand leur sortie est redirigée. Un même
//! flux peut donc mêler les deux : l'UTF-8 valide passe tel quel, et **seuls les octets qui n'en
//! sont pas** sont décodés par le repli (page de code OEM sous Windows).
//!
//! Limite : sur une page OEM à deux octets par caractère (932, 936…), les octets invalides sont
//! décodés par groupes qui ne suivent pas ces caractères. Et une paire d'octets OEM qui forme de
//! l'UTF-8 valide (CP850 `D2 82`, « Êé ») reste lue comme de l'UTF-8.

use super::OutputStream;

/// Décodage d'octets qui ne sont pas de l'UTF-8.
pub type Fallback = fn(&[u8]) -> String;

/// Normalise les deux flux d'une exécution, chacun avec son caractère en cours.
#[derive(Debug)]
pub struct Utf8Normalizer {
    fallback: Fallback,
    pending_stdout: Vec<u8>,
    pending_stderr: Vec<u8>,
}

impl Utf8Normalizer {
    pub fn new(fallback: Fallback) -> Self {
        Self {
            fallback,
            pending_stdout: Vec::new(),
            pending_stderr: Vec::new(),
        }
    }

    /// Ajoute un morceau lu et rend ce qui est décodable, en UTF-8. Un caractère UTF-8 commencé
    /// en fin de morceau est gardé pour le suivant : il n'est jamais confié au repli.
    pub fn push(&mut self, stream: OutputStream, bytes: &[u8]) -> Vec<u8> {
        let fallback = self.fallback;
        let pending = self.pending_mut(stream);
        pending.extend_from_slice(bytes);
        let mut out = Vec::with_capacity(pending.len());
        let mut done = 0;
        while done < pending.len() {
            let rest = &pending[done..];
            let Err(error) = std::str::from_utf8(rest) else {
                out.extend_from_slice(rest);
                done = pending.len();
                break;
            };
            let (valid, invalid) = rest.split_at(error.valid_up_to());
            out.extend_from_slice(valid);
            done += valid.len();
            // Sans longueur d'erreur : séquence UTF-8 incomplète, à compléter.
            let Some(len) = error.error_len() else {
                break;
            };
            out.extend_from_slice(fallback(&invalid[..len]).as_bytes());
            done += len;
        }
        pending.drain(..done);
        out
    }

    /// Fin d'un flux : ce qui reste ne sera plus complété, c'est donc un texte du repli (un « Ê »
    /// final en CP850 a la forme d'un début de caractère UTF-8).
    pub fn finish(&mut self, stream: OutputStream) -> Vec<u8> {
        let rest = std::mem::take(self.pending_mut(stream));
        if rest.is_empty() {
            return rest;
        }
        (self.fallback)(&rest).into_bytes()
    }

    fn pending_mut(&mut self, stream: OutputStream) -> &mut Vec<u8> {
        match stream {
            OutputStream::Stdout => &mut self.pending_stdout,
            OutputStream::Stderr => &mut self.pending_stderr,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Extrait de la page de code 850 : ce que les tests écrivent hors ASCII.
    fn cp850(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|&byte| match byte {
                0x82 => 'é',
                0x87 => 'ç',
                0x88 => 'ê',
                0xD2 => 'Ê',
                0xFF => '\u{A0}',
                ascii if ascii.is_ascii() => char::from(ascii),
                _ => '?',
            })
            .collect()
    }

    /// Repli visible : toute utilisation laisse une trace dans la sortie.
    fn traced(_: &[u8]) -> String {
        "<OEM>".to_owned()
    }

    /// Sortie complète d'un flux lu en `chunks`.
    fn normalized<'a>(fallback: Fallback, chunks: impl IntoIterator<Item = &'a [u8]>) -> String {
        let mut normalizer = Utf8Normalizer::new(fallback);
        let mut bytes = Vec::new();
        for chunk in chunks {
            let out = normalizer.push(OutputStream::Stdout, chunk);
            assert!(std::str::from_utf8(&out).is_ok(), "morceau émis : {out:?}");
            bytes.extend(out);
        }
        bytes.extend(normalizer.finish(OutputStream::Stdout));
        String::from_utf8(bytes).expect("utf-8")
    }

    /// Sortie de `ping 127.0.0.1` d'un Windows en français, reconstituée en CP850 (non capturée).
    const PING: &[u8] =
        b"\r\nEnvoi d'une requ\x88te 'Ping'  127.0.0.1 avec 32 octets de donn\x82es\xff:\r\n\
        R\x82ponse de 127.0.0.1\xff: octets=32 temps<1ms TTL=128\r\n\
        Dur\x82e approximative des boucles en millisecondes\xff:\r\n\
        \x20   Paquets\xff: envoy\x82s = 1, re\x87us = 1, perdus = 0 (perte 0%)\r\n";

    #[test]
    fn la_sortie_de_ping_en_francais_garde_ses_accents() {
        let expected = "\r\nEnvoi d'une requête 'Ping'  127.0.0.1 avec 32 octets de données\u{A0}:\r\n\
            Réponse de 127.0.0.1\u{A0}: octets=32 temps<1ms TTL=128\r\n\
            Durée approximative des boucles en millisecondes\u{A0}:\r\n\
            \x20   Paquets\u{A0}: envoyés = 1, reçus = 1, perdus = 0 (perte 0%)\r\n";
        assert_eq!(normalized(cp850, [PING]), expected);
        assert_eq!(normalized(cp850, PING.chunks(1)), expected);
    }

    #[test]
    fn l_utf8_valide_passe_tel_quel_sans_repli() {
        let text = "Réponse : é€😀\r\n";
        assert_eq!(normalized(traced, [text.as_bytes()]), text);
    }

    #[test]
    fn un_caractere_utf8_coupe_entre_deux_morceaux_n_est_jamais_pris_pour_de_l_oem() {
        let text = "é€😀 fin";
        let bytes = text.as_bytes();
        assert_eq!(normalized(traced, bytes.chunks(1)), text);
        for cut in 0..=bytes.len() {
            let (head, tail) = bytes.split_at(cut);
            assert_eq!(normalized(traced, [head, tail]), text, "coupe en {cut}");
        }
    }

    #[test]
    fn un_morceau_mele_l_utf8_de_cmd_et_l_oem_d_un_programme() {
        let mut chunk = "Début €\r\n".as_bytes().to_vec();
        chunk.extend_from_slice(b"R\x82ponse\r\n");
        chunk.extend_from_slice("terminé\r\n".as_bytes());
        assert_eq!(
            normalized(cp850, [chunk.as_slice()]),
            "Début €\r\nRéponse\r\nterminé\r\n"
        );
    }

    #[test]
    fn un_dernier_octet_oem_en_forme_de_debut_utf8_n_est_pas_perdu() {
        assert_eq!(normalized(cp850, [b"PR\xd2".as_slice()]), "PRÊ");
    }

    #[test]
    fn la_sortie_powershell_est_inchangee() {
        // PowerShell écrit en UTF-8 (préambule) : octets identiques, morceau par morceau.
        let output = "Réponse de 127.0.0.1\u{A0}: « données » ✓\r\n".repeat(400);
        let mut normalizer = Utf8Normalizer::new(traced);
        let mut bytes = Vec::new();
        for chunk in output.as_bytes().chunks(super::super::READ_CHUNK) {
            bytes.extend(normalizer.push(OutputStream::Stdout, chunk));
        }
        assert!(normalizer.finish(OutputStream::Stdout).is_empty());
        assert_eq!(bytes, output.into_bytes());
    }

    #[test]
    fn chaque_flux_garde_son_caractere_en_cours() {
        let mut normalizer = Utf8Normalizer::new(traced);
        let e = "é".as_bytes();
        assert!(normalizer.push(OutputStream::Stdout, &e[..1]).is_empty());
        assert_eq!(normalizer.push(OutputStream::Stderr, b"x"), b"x");
        assert_eq!(normalizer.push(OutputStream::Stdout, &e[1..]), e);
    }
}
