//! Portée d'organisation : ce qu'exige toute fonction qui lit ou écrit une ressource d'organisation
//! (CDC §7.5, C1 et C2).
//!
//! Un [`OrgScope`] ne se fabrique pas librement : ses champs sont privés et il n'existe que trois
//! façons d'en obtenir un, chacune nommée pour ce qu'elle engage :
//! - [`OrgScope::from_verified_claims`] : la couche API, **après** vérification du jeton Better Auth ;
//! - [`OrgScope::system_for`] : opérations système et CLI exécutée sur le serveur (E8) ;
//! - [`crate::Database::authenticate_agent`] et [`crate::Database::enroll_agent`] : un agent, identifié
//!   par sa clé ou par un jeton d'enrôlement valable.
//!
//! Sans portée, aucune fonction d'accès aux ressources n'est appelable : une requête sans
//! organisation ne compile pas.
//!
//! ```compile_fail
//! // Les champs sont privés : impossible de forger une portée.
//! let scope = rmm_server_core::OrgScope { org: todo!(), actor: todo!(), role: None, source_ip: None };
//! ```
//!
//! ```compile_fail
//! # async fn f(db: rmm_server_core::Database, id: rmm_server_core::MachineId) {
//! // Pas de lecture de machine sans portée d'organisation.
//! let machine = db.get_machine(id).await;
//! # }
//! ```

use std::fmt;
use std::net::IpAddr;

use rmm_protocol::ids::AgentId;

use crate::authz::{Capability, Decision, decide};
use crate::error::{Error, Result};
use crate::features::{OrgFeature, OrgFeatures};

const MAX_EXTERNAL_ID_LEN: usize = 255;

fn validate_external_id(kind: &str, value: &str) -> Result<()> {
    if value.is_empty() || value.len() > MAX_EXTERNAL_ID_LEN || value.chars().any(char::is_control)
    {
        return Err(Error::Invalid(format!(
            "{kind} : 1 à {MAX_EXTERNAL_ID_LEN} caractères imprimables attendus"
        )));
    }
    Ok(())
}

/// Identifiant d'une organisation Better Auth (chaîne opaque, sans clé étrangère vers les tables
/// de Better Auth : elles vivent dans le schéma `public` et sont migrées par la console).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OrgId(String);

impl OrgId {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        validate_external_id("identifiant d'organisation", &value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for OrgId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OrgId({})", self.0)
    }
}

impl fmt::Display for OrgId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Identifiant d'un utilisateur Better Auth.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct UserId(String);

impl UserId {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        validate_external_id("identifiant d'utilisateur", &value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for UserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "UserId({})", self.0)
    }
}

/// Rôle d'un membre dans une organisation (valeur `member.role` de Better Auth).
///
/// Les rôles sont emboîtés : chacun a au moins les capacités du suivant (vérifié par test). Un membre
/// à plusieurs rôles a donc les droits du plus élevé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OrgRole {
    Viewer,
    Technician,
    Admin,
    Owner,
}

impl OrgRole {
    pub const ALL: [OrgRole; 4] = [Self::Owner, Self::Admin, Self::Technician, Self::Viewer];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Technician => "technician",
            Self::Viewer => "viewer",
        }
    }

    /// Lit `member.role` de Better Auth, qui peut lister plusieurs rôles séparés par des virgules.
    ///
    /// Un rôle inconnu fait échouer la lecture : on ne devine pas les droits d'un rôle qu'on ne
    /// connaît pas.
    pub fn from_better_auth(value: &str) -> Result<Self> {
        let mut best: Option<Self> = None;
        for part in value.split(',') {
            let role = match part.trim() {
                "owner" => Self::Owner,
                "admin" => Self::Admin,
                "technician" => Self::Technician,
                "viewer" => Self::Viewer,
                other => {
                    return Err(Error::Invalid(format!(
                        "rôle d'organisation inconnu : {other:?}"
                    )));
                }
            };
            best = Some(best.map_or(role, |b| b.max(role)));
        }
        best.ok_or_else(|| Error::Invalid("rôle d'organisation vide".into()))
    }
}

/// Rôle global (plugin `admin` de Better Auth). Il ne donne **aucun** droit dans une organisation :
/// un administrateur de l'instance agit dans une organisation comme membre (avec son rôle), ou par la
/// CLI du serveur ([`OrgScope::system_for`]). Pas de contournement implicite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalRole {
    Admin,
    User,
}

impl GlobalRole {
    /// `admin` donne l'administration de l'instance ; toute autre valeur (y compris absente) vaut
    /// `user`.
    pub fn from_better_auth(value: Option<&str>) -> Self {
        match value {
            Some(v) if v.split(',').any(|r| r.trim() == "admin") => Self::Admin,
            _ => Self::User,
        }
    }
}

/// Qui agit. Écrit tel quel dans le journal d'audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    User(UserId),
    /// Opération système ou CLI, avec sa raison (ex. `"cli"`, `"purge-retention"`).
    System(&'static str),
    Agent(AgentId),
}

impl Actor {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::User(_) => "user",
            Self::System(_) => "system",
            Self::Agent(_) => "agent",
        }
    }

    pub fn id(&self) -> String {
        match self {
            Self::User(user) => user.as_str().to_owned(),
            Self::System(reason) => format!("system:{reason}"),
            Self::Agent(agent) => agent.to_string(),
        }
    }
}

/// Canal par lequel arrive une requête d'utilisateur. Recopié dans le journal d'audit : une lecture
/// ou un refus par un agent IA (serveur MCP) ne se confond pas avec une action faite dans la console.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Channel {
    /// Console (API `/api/v1`), ou opération sans canal particulier.
    #[default]
    Console,
    /// Serveur MCP (ADR 0018), au nom d'un client OAuth.
    Mcp {
        /// Client OAuth du jeton (`azp` ou `client_id`).
        client_id: String,
        /// Nom du client, s'il est connu.
        client_name: Option<String>,
    },
}

/// Portée d'organisation exigée par toute fonction qui touche une ressource d'organisation.
#[derive(Debug, Clone)]
pub struct OrgScope {
    org: OrgId,
    actor: Actor,
    role: Option<OrgRole>,
    source_ip: Option<IpAddr>,
    channel: Channel,
    /// Interrupteurs de l'organisation (ADR 0026), lus en base par la couche API. Tout activé tant
    /// qu'ils ne sont pas posés.
    features: OrgFeatures,
}

impl OrgScope {
    /// Portée d'un utilisateur, construite par la couche API **à partir de claims déjà vérifiés**
    /// (signature du jeton, organisation active, rôle du membre dans cette organisation).
    pub fn from_verified_claims(org: OrgId, user: UserId, role: OrgRole) -> Self {
        Self {
            org,
            actor: Actor::User(user),
            role: Some(role),
            source_ip: None,
            channel: Channel::Console,
            features: OrgFeatures::default(),
        }
    }

    /// Portée d'une opération système ou de la CLI exécutée sur le serveur. Toutes les capacités lui
    /// sont accordées : c'est le chemin de reprise (E8). Ne jamais l'utiliser pour servir une requête
    /// réseau d'un utilisateur.
    pub fn system_for(org: OrgId, reason: &'static str) -> Self {
        Self {
            org,
            actor: Actor::System(reason),
            role: None,
            source_ip: None,
            channel: Channel::Console,
            features: OrgFeatures::default(),
        }
    }

    /// Portée d'un agent dont l'organisation a **déjà** été établie par la couche d'accès aux
    /// données (poignée de main de la passerelle, session du relais ouverte au travers d'une
    /// portée). Aucune capacité : elle ne sert qu'à journaliser ce que l'agent rapporte.
    pub fn for_agent(org: OrgId, agent: AgentId) -> Self {
        Self {
            org,
            actor: Actor::Agent(agent),
            role: None,
            source_ip: None,
            channel: Channel::Console,
            features: OrgFeatures::default(),
        }
    }

    /// IP source de la requête, telle qu'établie par [`crate::ip::client_ip`]. Journalisée.
    pub fn with_source_ip(mut self, ip: IpAddr) -> Self {
        self.source_ip = Some(ip);
        self
    }

    /// Interrupteurs de l'organisation (ADR 0026), tels que lus en base pour cette requête.
    pub fn with_features(mut self, features: OrgFeatures) -> Self {
        self.features = features;
        self
    }

    pub fn features(&self) -> &OrgFeatures {
        &self.features
    }

    /// Canal de la requête ([`Channel::Console`] par défaut), recopié dans le journal d'audit.
    pub fn with_channel(mut self, channel: Channel) -> Self {
        self.channel = channel;
        self
    }

    pub fn channel(&self) -> &Channel {
        &self.channel
    }

    pub fn org_id(&self) -> &OrgId {
        &self.org
    }

    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    pub fn role(&self) -> Option<OrgRole> {
        self.role
    }

    pub fn source_ip(&self) -> Option<IpAddr> {
        self.source_ip
    }

    /// L'acteur a-t-il cette capacité ? Utilisateur : [`decide`] **et** l'interrupteur de
    /// l'organisation ([`OrgFeatures::allows`]) ; système : oui ; agent : non (un agent n'agit que
    /// sur sa propre machine, par des fonctions dédiées).
    pub fn can(&self, capability: Capability) -> bool {
        match (&self.actor, self.role) {
            (Actor::System(_), _) => true,
            (Actor::User(_), Some(role)) => {
                decide(role, capability) == Decision::Allow && self.features.allows(capability)
            }
            (Actor::User(_), None) | (Actor::Agent(_), _) => false,
        }
    }

    /// Capacité accordée par le **rôle seul**, sans l'interrupteur de l'organisation. Réservée à ce
    /// qui arrête ou suit ce qui tourne déjà (annuler une exécution ou un déploiement, arrêter une
    /// session d'agent IA) : couper une fonctionnalité empêche de lancer, jamais d'arrêter (#57,
    /// ADR 0026). Système : oui ; agent : non.
    pub fn can_by_role(&self, capability: Capability) -> bool {
        match (&self.actor, self.role) {
            (Actor::System(_), _) => true,
            (Actor::User(_), Some(role)) => decide(role, capability) == Decision::Allow,
            (Actor::User(_), None) | (Actor::Agent(_), _) => false,
        }
    }

    /// Fonctionnalité coupée par l'organisation qui retire cette capacité à l'utilisateur, alors
    /// que son rôle la lui donne : la couche API le dit dans son refus (`feature_disabled`).
    pub fn disabled_feature(&self, capability: Capability) -> Option<OrgFeature> {
        match (&self.actor, self.role) {
            (Actor::User(_), Some(role)) if decide(role, capability) == Decision::Allow => {
                self.features.blocking(capability)
            }
            _ => None,
        }
    }

    /// Comme [`OrgScope::can`], en erreur typée.
    pub fn require(&self, capability: Capability) -> Result<()> {
        if self.can(capability) {
            Ok(())
        } else {
            Err(Error::Forbidden(capability))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_identifiant_d_organisation_vide_ou_a_caractere_de_controle_est_refuse() {
        assert!(OrgId::new("").is_err());
        assert!(OrgId::new("a\nb").is_err());
        assert!(OrgId::new("x".repeat(256)).is_err());
        assert_eq!(OrgId::new("org_123").expect("valide").as_str(), "org_123");
    }

    #[test]
    fn le_role_better_auth_se_lit_et_garde_le_plus_eleve() {
        assert_eq!(
            OrgRole::from_better_auth("viewer").ok(),
            Some(OrgRole::Viewer)
        );
        assert_eq!(
            OrgRole::from_better_auth("technician, admin").ok(),
            Some(OrgRole::Admin)
        );
        assert!(OrgRole::from_better_auth("member").is_err());
        assert!(OrgRole::from_better_auth("viewer,superuser").is_err());
        assert!(OrgRole::from_better_auth("").is_err());
    }

    #[test]
    fn le_role_global_admin_ne_vient_que_de_la_valeur_admin() {
        assert_eq!(
            GlobalRole::from_better_auth(Some("admin")),
            GlobalRole::Admin
        );
        assert_eq!(
            GlobalRole::from_better_auth(Some("user,admin")),
            GlobalRole::Admin
        );
        assert_eq!(GlobalRole::from_better_auth(Some("user")), GlobalRole::User);
        assert_eq!(GlobalRole::from_better_auth(None), GlobalRole::User);
    }

    #[test]
    fn la_portee_systeme_a_tout_l_agent_rien_l_utilisateur_selon_son_role() {
        let org = OrgId::new("org").expect("org");
        let system = OrgScope::system_for(org.clone(), "test");
        let agent = OrgScope::for_agent(org.clone(), AgentId::from_public_key(&[1; 32]));
        let viewer =
            OrgScope::from_verified_claims(org, UserId::new("u").expect("user"), OrgRole::Viewer);
        for capability in Capability::ALL {
            assert!(system.can(capability));
            assert!(!agent.can(capability));
        }
        assert!(viewer.can(Capability::ViewMachines));
        assert!(matches!(
            viewer.require(Capability::RunCommands),
            Err(Error::Forbidden(Capability::RunCommands))
        ));
    }

    #[test]
    fn un_interrupteur_coupe_retire_la_capacite_meme_a_l_owner_mais_pas_au_systeme() {
        let org = OrgId::new("org").expect("org");
        let off = OrgFeatures {
            terminal: false,
            ..OrgFeatures::default()
        };
        let owner = OrgScope::from_verified_claims(
            org.clone(),
            UserId::new("u").expect("user"),
            OrgRole::Owner,
        )
        .with_features(off);
        assert!(!owner.can(Capability::OpenTerminal));
        assert_eq!(
            owner.disabled_feature(Capability::OpenTerminal),
            Some(OrgFeature::Terminal)
        );
        assert!(owner.can(Capability::RunCommands));
        assert!(owner.can(Capability::ManageFeatures));
        assert_eq!(owner.disabled_feature(Capability::RunCommands), None);

        // Refus du rôle : ce n'est pas l'interrupteur qui refuse.
        let viewer = OrgScope::from_verified_claims(
            org.clone(),
            UserId::new("v").expect("user"),
            OrgRole::Viewer,
        )
        .with_features(off);
        assert_eq!(viewer.disabled_feature(Capability::OpenTerminal), None);

        let system = OrgScope::system_for(org, "test").with_features(off);
        assert!(system.can(Capability::OpenTerminal));
    }
}
