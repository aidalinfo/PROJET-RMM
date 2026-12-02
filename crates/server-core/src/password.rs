//! Mots de passe saisis dans la console pour une ressource de l'organisation (page publique de
//! téléchargement de l'agent Android, ADR 0027) : **même schéma que Better Auth**, qui hache ceux
//! des comptes de la console (`better-auth/crypto`, version 1.7) :
//!
//! - mot de passe normalisé en NFKC ;
//! - sel : 16 octets aléatoires écrits en hexadécimal, et c'est **cette chaîne** (32 caractères) qui
//!   sert de sel à scrypt, pas les 16 octets ;
//! - scrypt N = 16 384, r = 16, p = 1, clé de 64 octets (32 Mio de mémoire par calcul) ;
//! - forme stockée : `<sel hex>:<clé hex>`, comparée en temps constant.
//!
//! Le calcul est volontairement coûteux : l'appelant le fait hors du fil asynchrone
//! (`spawn_blocking`) et borne le nombre d'essais **avant** de le lancer.

use std::fmt;

use subtle::ConstantTimeEq;
use unicode_normalization::UnicodeNormalization;

use crate::error::{Error, Result};

/// Longueur minimale et maximale d'un mot de passe, en caractères (bornes de Better Auth).
pub const MIN_PASSWORD_CHARS: usize = 8;
pub const MAX_PASSWORD_CHARS: usize = 128;

const LOG_N: u8 = 14;
const R: u32 = 16;
const P: u32 = 1;
const KEY_LEN: usize = 64;
const SALT_LEN: usize = 16;

/// Mot de passe reçu en clair. Pas de `Debug` lisible ni de `Display` : il ne doit jamais finir
/// dans un journal ni dans un message d'erreur.
pub struct Password(String);

impl Password {
    /// Mot de passe à **définir** : de [`MIN_PASSWORD_CHARS`] à [`MAX_PASSWORD_CHARS`] caractères,
    /// sans caractère de contrôle. Le message d'erreur ne cite jamais la valeur.
    pub fn new(value: String) -> Result<Self> {
        let count = value.chars().count();
        if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&count)
            || value.chars().any(char::is_control)
        {
            return Err(Error::Invalid(format!(
                "mot de passe : {MIN_PASSWORD_CHARS} à {MAX_PASSWORD_CHARS} caractères, sans \
                 caractère de contrôle"
            )));
        }
        Ok(Self(value))
    }

    /// Mot de passe **présenté** pour être vérifié : aucune règle de forme (il est comparé, pas
    /// enregistré), seulement une borne de taille pour ne pas hacher un corps démesuré.
    pub fn presented(value: String) -> Option<Self> {
        (value.len() <= MAX_PASSWORD_CHARS * 4).then_some(Self(value))
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(…)")
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn derive(password: &Password, salt: &str) -> Result<[u8; KEY_LEN]> {
    let params = scrypt::Params::new(LOG_N, R, P, KEY_LEN)
        .map_err(|_| Error::Invalid("paramètres scrypt refusés".into()))?;
    let normalized: String = password.0.nfkc().collect();
    let mut key = [0u8; KEY_LEN];
    scrypt::scrypt(normalized.as_bytes(), salt.as_bytes(), &params, &mut key)
        .map_err(|_| Error::Invalid("longueur de clé scrypt refusée".into()))?;
    Ok(key)
}

/// Haché du mot de passe, au format de Better Auth (`<sel hex>:<clé hex>`). Calcul coûteux.
pub fn hash_password(password: &Password) -> Result<String> {
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt)
        .map_err(|_| Error::Invalid("générateur aléatoire du système indisponible".into()))?;
    let salt = hex(&salt);
    let key = derive(password, &salt)?;
    Ok(format!("{salt}:{}", hex(&key)))
}

/// Le mot de passe correspond-il au haché ? Un haché mal formé ne correspond à rien. Calcul
/// coûteux ; comparaison en temps constant.
pub fn verify_password(password: &Password, hash: &str) -> bool {
    let Some((salt, expected)) = hash.split_once(':') else {
        return false;
    };
    if salt.is_empty() || expected.len() != KEY_LEN * 2 {
        return false;
    }
    match derive(password, salt) {
        Ok(key) => bool::from(hex(&key).as_bytes().ct_eq(expected.as_bytes())),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Produit par `hashPassword("Mot de passe é 1")` de `better-auth/crypto` 1.7.28 (job Sève
    /// j_mx5rw0wm70ll) : un mot de passe défini dans la console se vérifie de la même façon.
    const BETTER_AUTH_HASH: &str = "3cfd8c555460ecc6e358f20e57006c62:3c9ac028e646d86a8bd943aae401b63e9399c857990db22f44fee07ac0ad1e102d5c96b4ffb92e3b8097f66b77522c6716cd40a330e29b861d60760a608ded67";

    fn presented(value: &str) -> Password {
        Password::presented(value.to_owned()).expect("mot de passe présenté")
    }

    #[test]
    fn un_hache_de_better_auth_se_verifie() {
        assert!(verify_password(
            &presented("Mot de passe é 1"),
            BETTER_AUTH_HASH
        ));
        // NFKC : « é » décomposé (e + accent combinant) est le même mot de passe.
        assert!(verify_password(
            &presented("Mot de passe e\u{301} 1"),
            BETTER_AUTH_HASH
        ));
        assert!(!verify_password(
            &presented("Mot de passe e 1"),
            BETTER_AUTH_HASH
        ));
    }

    #[test]
    fn un_hache_produit_ici_a_la_forme_de_better_auth_et_se_verifie() {
        let password = Password::new("correct horse battery".into()).expect("mot de passe");
        let hash = hash_password(&password).expect("haché");
        let (salt, key) = hash.split_once(':').expect("forme sel:clé");
        assert_eq!(salt.len(), 32);
        assert_eq!(key.len(), 128);
        assert!(hash.bytes().all(|b| b == b':' || b.is_ascii_hexdigit()));
        assert!(verify_password(&presented("correct horse battery"), &hash));
        assert!(!verify_password(&presented("correct horse batterY"), &hash));
        assert_ne!(
            hash,
            hash_password(&password).expect("haché"),
            "sel aléatoire"
        );
    }

    #[test]
    fn un_hache_mal_forme_ne_correspond_a_rien() {
        for hash in ["", ":", "abc", "abc:def", &format!(":{}", "0".repeat(128))] {
            assert!(!verify_password(&presented("peu importe"), hash), "{hash}");
        }
    }

    #[test]
    fn les_bornes_du_mot_de_passe_sont_celles_de_better_auth_et_sa_valeur_ne_fuit_pas() {
        assert!(Password::new("court".into()).is_err());
        assert!(Password::new("x".repeat(129)).is_err());
        assert!(Password::new("avec\nretour".into()).is_err());
        let error = Password::new("secret".into()).expect_err("trop court");
        assert!(!error.to_string().contains("secret"));
        assert_eq!(
            format!("{:?}", Password::new("très secret".into()).expect("ok")),
            "Password(…)"
        );
        assert!(Password::presented("x".repeat(10_000)).is_none());
    }
}
