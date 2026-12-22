//! Forme du jeton d'enrôlement, contrôlée par les installeurs des agents avant d'écrire quoi que ce
//! soit sur le poste (issue #336).
//!
//! Deux générateurs émettent ce format, inchangé depuis le premier jeton : `generate_secret`
//! (`crates/server-core/src/repo/enrollment.rs`) et `generateEnrollmentToken`
//! (`apps/console/server/lib/cli/operations.ts`). Le changer ferait refuser les nouveaux jetons par
//! les installeurs déjà diffusés.

/// Préfixe de tout jeton d'enrôlement.
pub const TOKEN_PREFIX: &str = "rmm_enr_";

/// Longueur de la partie aléatoire : 256 bits en base64url, sans remplissage.
pub const TOKEN_SECRET_LEN: usize = 43;

/// Vrai si `token` a la forme d'un jeton émis par le serveur : le préfixe, puis exactement
/// [`TOKEN_SECRET_LEN`] caractères base64url. Ne dit rien de sa validité, que seul le serveur connaît.
/// Les blancs autour du jeton sont à retirer par l'appelant.
pub fn is_enrollment_token(token: &str) -> bool {
    token.strip_prefix(TOKEN_PREFIX).is_some_and(|secret| {
        secret.len() == TOKEN_SECRET_LEN
            && secret
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tout l'alphabet base64url utile, sur 43 caractères.
    const SECRET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcxyz0123456789-";

    fn token(secret: &str) -> String {
        format!("{TOKEN_PREFIX}{secret}")
    }

    #[test]
    fn un_jeton_emis_par_le_serveur_est_reconnu() {
        assert_eq!(SECRET.len(), TOKEN_SECRET_LEN);
        assert!(is_enrollment_token(&token(SECRET)));
        assert!(is_enrollment_token(&token(&"_".repeat(TOKEN_SECRET_LEN))));
    }

    #[test]
    fn tout_le_reste_est_refuse() {
        let valid = token(SECRET);
        let command = format!(
            "try {{ .\\rmm-agent.exe install --server-url 'wss://h/agent' --enrollment-token-file '{valid}' }}"
        );
        for refused in [
            String::new(),
            TOKEN_PREFIX.to_owned(),
            SECRET.to_owned(),
            command,
            // Trop court, trop long.
            token(&SECRET[1..]),
            token(&format!("{SECRET}A")),
            format!("{valid}{valid}"),
            // Hors alphabet : base64 standard, remplissage, blanc, accent, BOM.
            token(&format!("{}+", &SECRET[1..])),
            token(&format!("{}/", &SECRET[1..])),
            token(&format!("{}=", &SECRET[1..])),
            token(&format!("{} ", &SECRET[1..])),
            token(&format!("{}é", &SECRET[2..])),
            format!("\u{FEFF}{valid}"),
            format!("RMM_ENR_{SECRET}"),
        ] {
            assert!(!is_enrollment_token(&refused), "accepté : {refused:?}");
        }
    }
}
