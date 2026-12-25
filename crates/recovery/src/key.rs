//! Clé privée de secours, en transit seulement : lue sur l'entrée standard, écrite sur la sortie
//! standard. Elle ne va jamais dans un fichier, un argument ni un message d'erreur.

use std::io::Read;

use ed25519_dalek::SigningKey;
use zeroize::{Zeroize, Zeroizing};

use crate::ToolError;

/// Préfixe d'une ligne de clé privée : reconnaissable, et versionné.
const PREFIX: &str = "RMM-RECOVERY-KEY-1:";
const LINE_LEN: usize = PREFIX.len() + 64;
/// Deux lignes au plus (clé actuelle et suivante), fins de ligne Windows comprises.
const MAX_INPUT: usize = 2 * (LINE_LEN + 2);

/// Tire une clé de l'aléa du système.
pub fn generate() -> Result<SigningKey, ToolError> {
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut seed[..]).map_err(|error| ToolError::Random(error.to_string()))?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Ligne à donner à l'outil de chiffrement.
pub fn encode(key: &SigningKey) -> Zeroizing<String> {
    let seed = Zeroizing::new(key.to_bytes());
    let mut digits = Zeroizing::new([0u8; 64]);
    // Longueur exacte : l'erreur est impossible, mais rien ne la fait taire.
    if let Err(error) = hex::encode_to_slice(&seed[..], &mut digits[..]) {
        unreachable!("tampon de 64 chiffres pour 32 octets : {error}");
    }
    // Capacité exacte : pas de réallocation, qui laisserait une copie en mémoire.
    let mut line = Zeroizing::new(String::with_capacity(LINE_LEN + 1));
    line.push_str(PREFIX);
    for digit in digits.iter() {
        line.push(char::from(*digit));
    }
    line.push('\n');
    line
}

/// Lit une ou deux clés, une par ligne.
pub fn read(input: &mut dyn Read) -> Result<Vec<SigningKey>, ToolError> {
    // Un octet de plus que le maximum, pour distinguer « plein » de « trop long ».
    let mut buffer = Zeroizing::new([0u8; MAX_INPUT + 1]);
    let mut len = 0;
    while len < buffer.len() {
        match input.read(&mut buffer[len..]) {
            Ok(0) => break,
            Ok(read) => len += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(ToolError::Io("entrée standard".into(), error)),
        }
    }
    if len > MAX_INPUT {
        return Err(ToolError::PrivateKeyFormat);
    }
    let text = std::str::from_utf8(&buffer[..len]).map_err(|_| ToolError::PrivateKeyFormat)?;
    let mut keys = Vec::with_capacity(2);
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let digits = line
            .trim()
            .strip_prefix(PREFIX)
            .ok_or(ToolError::PrivateKeyFormat)?;
        let mut seed = [0u8; 32];
        let decoded = hex::decode_to_slice(digits, &mut seed);
        let key = SigningKey::from_bytes(&seed);
        seed.zeroize();
        // Le détail de l'erreur citerait un caractère de la clé.
        decoded.map_err(|_| ToolError::PrivateKeyFormat)?;
        keys.push(key);
    }
    if keys.is_empty() {
        return Err(ToolError::NoPrivateKey);
    }
    Ok(keys)
}

/// Prend, parmi les clés lues, celle qui correspond à `public_key`.
pub fn select<'a>(
    keys: &'a [SigningKey],
    public_key: &[u8; 32],
) -> Result<&'a SigningKey, ToolError> {
    keys.iter()
        .find(|key| &key.verifying_key().to_bytes() == public_key)
        .ok_or(ToolError::PrivateKeyMismatch)
}
