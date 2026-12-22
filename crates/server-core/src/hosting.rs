//! Mode d'exploitation de l'instance (`RMM_HOSTING_MODE`, ADR 0035 § 7, issue #107).
//!
//! Il dit seulement si l'instance est un service hébergé facturé : en mode auto-hébergé (défaut), rien
//! n'est compté pour facturer. Il n'ouvre ni ne ferme aucune fonction du produit (N6).

/// Variable d'environnement, lue par rmm-server et par la console avec les mêmes valeurs.
pub const HOSTING_MODE_ENV: &str = "RMM_HOSTING_MODE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HostingMode {
    /// Instance auto-hébergée : aucun relevé, aucune route d'usage facturable.
    #[default]
    SelfHosted,
    /// Service hébergé : relevé quotidien des appareils facturables.
    Hosted,
}

impl HostingMode {
    /// Valeur de [`HOSTING_MODE_ENV`] ; `None` si elle est inconnue.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "self-hosted" => Some(Self::SelfHosted),
            "hosted" => Some(Self::Hosted),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SelfHosted => "self-hosted",
            Self::Hosted => "hosted",
        }
    }

    pub fn is_hosted(self) -> bool {
        self == Self::Hosted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_heberge_par_defaut_et_valeurs_strictes() {
        assert_eq!(HostingMode::default(), HostingMode::SelfHosted);
        for mode in [HostingMode::SelfHosted, HostingMode::Hosted] {
            assert_eq!(HostingMode::parse(mode.as_str()), Some(mode));
        }
        for unknown in ["", "Hosted", "saas", "true"] {
            assert_eq!(HostingMode::parse(unknown), None, "{unknown:?}");
        }
    }
}
