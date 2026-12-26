//! Signature détachée des mises à jour (`docs/adr/0044-signature-detachee-des-mises-a-jour.md`).
//!
//! Ed25519 sur un court message texte ([`message`]) qui lie l'empreinte et la taille du binaire à sa
//! version et à sa cible (système, architecture). L'agent compose le message avec la version de
//! l'ordre et sa **propre** cible, puis accepte toute clé publique compilée dans le binaire
//! (`crates/agent/update-keys.txt`). `tools/release/sign-update.mjs` produit la signature : les deux
//! implémentations partagent un message de référence dans leurs tests.

use ed25519_dalek::{Signature, VerifyingKey};
use rmm_protocol::update::AgentUpdate;

/// Clés publiques compilées dans l'agent.
const EMBEDDED_KEYS: &str = include_str!("../../update-keys.txt");
/// Première ligne du message signé : sépare cet usage de tout autre usage d'Ed25519.
const DOMAIN: &str = "palmi-agent-update-v1";
/// Préfixe de la signature transportée.
const PREFIX: &str = "v1:";

/// Clé publique acceptée.
#[derive(Debug, Clone, PartialEq, Eq)]
struct UpdateKey {
    name: String,
    key: VerifyingKey,
}

/// Clés publiques acceptées pour une mise à jour (clé courante, clé de secours).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateKeys(Vec<UpdateKey>);

impl UpdateKeys {
    /// Lit `<nom> <64 chiffres hexadécimaux>` par ligne ; lignes vides et `#` ignorés. Une ligne
    /// illisible refuse tout le fichier.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut keys: Vec<UpdateKey> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let number = index + 1;
            let mut fields = line.split_whitespace();
            let (Some(name), Some(value), None) = (fields.next(), fields.next(), fields.next())
            else {
                return Err(format!("ligne {number} : « <nom> <clé publique> » attendu"));
            };
            let mut bytes = [0u8; 32];
            hex::decode_to_slice(value, &mut bytes)
                .map_err(|_| format!("ligne {number} : 64 chiffres hexadécimaux attendus"))?;
            let key = VerifyingKey::from_bytes(&bytes)
                .ok()
                .filter(|key| !key.is_weak())
                .ok_or_else(|| format!("ligne {number} : clé publique Ed25519 invalide"))?;
            if keys
                .iter()
                .any(|known| known.name == name || known.key == key)
            {
                return Err(format!("ligne {number} : nom ou clé en double"));
            }
            keys.push(UpdateKey {
                name: name.to_owned(),
                key,
            });
        }
        Ok(Self(keys))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Politique de signature des mises à jour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignaturePolicy {
    /// Signature d'une de ces clés exigée. Sans clé, toute mise à jour est refusée.
    Required(UpdateKeys),
    /// Aucune vérification : **tests seulement** (joue un agent installé avant l'ADR 0044, ou isole
    /// la bascule). Aucun hôte de l'agent ne la choisit.
    #[doc(hidden)]
    Disabled,
}

impl SignaturePolicy {
    /// Politique de l'agent livré : les clés compilées dans le binaire. L'absence de clé est dite au
    /// journal ; elle ne désactive jamais la vérification.
    pub fn embedded() -> Self {
        let keys = UpdateKeys::parse(EMBEDDED_KEYS).unwrap_or_else(|error| {
            tracing::error!(%error, "clés publiques de mise à jour illisibles");
            UpdateKeys::default()
        });
        if keys.is_empty() {
            tracing::warn!(
                "agent construit sans clé publique de mise à jour : auto-mise à jour indisponible \
                 (crates/agent/update-keys.txt)"
            );
        }
        Self::Required(keys)
    }

    /// Vrai si une mise à jour peut être acceptée : sinon l'agent n'annonce pas `SelfUpdate`.
    pub fn accepts_updates(&self) -> bool {
        match self {
            Self::Required(keys) => !keys.is_empty(),
            Self::Disabled => true,
        }
    }

    /// Vérifie la signature d'un ordre pour la cible de ce binaire. `Err` : motif du refus.
    pub fn check(&self, order: &AgentUpdate) -> Result<(), String> {
        let keys = match self {
            Self::Disabled => return Ok(()),
            Self::Required(keys) => keys,
        };
        if keys.is_empty() {
            return Err("agent construit sans clé publique de mise à jour".into());
        }
        let Some(text) = order.signature.as_deref() else {
            return Err("signature de la mise à jour absente".into());
        };
        let signature = decode(text)
            .ok_or("signature de la mise à jour illisible (« v1: » et 128 chiffres attendus)")?;
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        let message = message(
            &order.version,
            os,
            arch,
            order.artifact.size,
            &order.artifact.sha256,
        );
        let signer = keys
            .0
            .iter()
            .find(|known| {
                known
                    .key
                    .verify_strict(message.as_bytes(), &signature)
                    .is_ok()
            })
            .ok_or_else(|| {
                format!(
                    "signature de la mise à jour non valable pour la version {} ({os}/{arch})",
                    order.version
                )
            })?;
        tracing::info!(version = %order.version, key = %signer.name, "signature de la mise à jour vérifiée");
        Ok(())
    }
}

fn decode(text: &str) -> Option<Signature> {
    let mut bytes = [0u8; 64];
    hex::decode_to_slice(text.strip_prefix(PREFIX)?, &mut bytes).ok()?;
    Some(Signature::from_bytes(&bytes))
}

/// Message signé (ADR 0044 § 1). La version est déjà validée : ni espace ni fin de ligne.
fn message(version: &str, os: &str, arch: &str, size: u64, sha256: &[u8; 32]) -> String {
    let digest = hex::encode(sha256);
    format!("{DOMAIN}\nversion={version}\nos={os}\narch={arch}\nsize={size}\nsha256={digest}\n")
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::{Signer, SigningKey};
    use rmm_protocol::package::Artifact;

    use super::*;

    const VERSION: &str = "0.3.0";
    const OS: &str = std::env::consts::OS;
    const ARCH: &str = std::env::consts::ARCH;

    /// Clé jetable, créée à chaque test.
    fn throwaway() -> SigningKey {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).expect("aléa");
        SigningKey::from_bytes(&seed)
    }

    fn line(name: &str, key: &SigningKey) -> String {
        format!("{name} {}\n", hex::encode(key.verifying_key().to_bytes()))
    }

    fn policy(keys: &[(&str, &SigningKey)]) -> SignaturePolicy {
        let text: String = keys.iter().map(|(name, key)| line(name, key)).collect();
        SignaturePolicy::Required(UpdateKeys::parse(&text).expect("clés"))
    }

    fn order(signature: Option<String>) -> AgentUpdate {
        AgentUpdate {
            version: VERSION.into(),
            artifact: Artifact {
                url: "/packages/agent/x".into(),
                size: 10,
                sha256: [7u8; 32],
            },
            signature,
            rollback_after_secs: 60,
        }
    }

    fn sign(key: &SigningKey, version: &str, os: &str, arch: &str, size: u64, sha: u8) -> String {
        let signed = key.sign(message(version, os, arch, size, &[sha; 32]).as_bytes());
        format!("v1:{}", hex::encode(signed.to_bytes()))
    }

    /// Même texte dans `tools/release/sign-update.test.mjs` : les deux formats ne divergent pas.
    #[test]
    fn le_message_signe_est_celui_de_reference() {
        assert_eq!(
            message("0.18.0", "linux", "x86_64", 12345, &[0xab; 32]),
            format!(
                "palmi-agent-update-v1\nversion=0.18.0\nos=linux\narch=x86_64\nsize=12345\nsha256={}\n",
                "ab".repeat(32)
            )
        );
    }

    #[test]
    fn la_cle_courante_et_la_cle_de_secours_sont_acceptees() {
        let (current, spare) = (throwaway(), throwaway());
        let policy = policy(&[("courante", &current), ("secours", &spare)]);
        for key in [&current, &spare] {
            let signature = sign(key, VERSION, OS, ARCH, 10, 7);
            assert_eq!(policy.check(&order(Some(signature))), Ok(()));
        }
    }

    #[test]
    fn une_signature_absente_ou_illisible_est_refusee() {
        let key = throwaway();
        let policy = policy(&[("courante", &key)]);
        let absent = policy.check(&order(None)).expect_err("refus");
        assert!(absent.contains("absente"), "{absent}");
        let good = sign(&key, VERSION, OS, ARCH, 10, 7);
        for bad in [
            "",
            "v1:",
            "v1:zz",
            good.trim_start_matches("v1:"),
            &good.replacen("v1:", "v2:", 1),
            &good[..good.len() - 2],
            &format!("{good}00"),
        ] {
            let reason = policy
                .check(&order(Some(bad.to_owned())))
                .expect_err("refus");
            assert!(reason.contains("illisible"), "{bad} : {reason}");
        }
    }

    #[test]
    fn une_signature_ne_vaut_que_pour_sa_cle_sa_version_sa_cible_et_son_fichier() {
        let key = throwaway();
        let policy = policy(&[("courante", &key)]);
        let other_os = if OS == "windows" { "linux" } else { "windows" };
        let other_arch = if ARCH == "x86_64" {
            "aarch64"
        } else {
            "x86_64"
        };
        let mut altered = sign(&key, VERSION, OS, ARCH, 10, 7).into_bytes();
        altered[10] = if altered[10] == b'0' { b'1' } else { b'0' };
        for (what, signature) in [
            ("fausse", String::from_utf8(altered).expect("ASCII")),
            ("autre clé", sign(&throwaway(), VERSION, OS, ARCH, 10, 7)),
            ("autre version", sign(&key, "0.2.0", OS, ARCH, 10, 7)),
            ("autre système", sign(&key, VERSION, other_os, ARCH, 10, 7)),
            (
                "autre architecture",
                sign(&key, VERSION, OS, other_arch, 10, 7),
            ),
            ("autre taille", sign(&key, VERSION, OS, ARCH, 11, 7)),
            ("autre empreinte", sign(&key, VERSION, OS, ARCH, 10, 8)),
        ] {
            let reason = policy.check(&order(Some(signature))).expect_err(what);
            assert!(reason.contains("non valable"), "{what} : {reason}");
        }
    }

    #[test]
    fn sans_cle_toute_mise_a_jour_est_refusee() {
        let policy = SignaturePolicy::Required(UpdateKeys::default());
        assert!(!policy.accepts_updates());
        let signature = sign(&throwaway(), VERSION, OS, ARCH, 10, 7);
        let reason = policy.check(&order(Some(signature))).expect_err("refus");
        assert!(reason.contains("sans clé publique"), "{reason}");
    }

    #[test]
    fn un_fichier_de_cles_mal_forme_est_refuse() {
        let key = throwaway();
        let good = line("courante", &key);
        assert!(UpdateKeys::parse(&format!("# note\n\n{good}")).is_ok());
        for bad in [
            "courante".to_owned(),
            "courante abcd".to_owned(),
            format!("{} reste", good.trim()),
            format!("{good}{good}"),
            format!("{good}{}", line("secours", &key)),
            format!("faible 01{}", "00".repeat(31)),
        ] {
            assert!(UpdateKeys::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn le_fichier_de_cles_du_depot_se_lit() {
        assert!(UpdateKeys::parse(EMBEDDED_KEYS).is_ok());
    }
}
