//! IP source du plan opérateur et listes d'IP par organisation (S14, §7.6, annexe C.7, R11).
//!
//! Deux fonctions pures, testées sans base :
//! - [`client_ip`] établit l'IP du client. L'en-tête `X-Forwarded-For` est déclarable par n'importe
//!   qui : il n'est lu **que si le pair TCP est un proxy déclaré de confiance**, et on y prend, en
//!   partant de la droite, la première adresse qui n'est pas elle-même un proxy de confiance ;
//! - [`evaluate_allowlist`] confronte cette IP à la liste de l'organisation.
//!
//! **Liste vide.** Une organisation **sans aucune entrée** n'est pas restreinte
//! ([`IpDecision::Unrestricted`]) ; une organisation dont **toutes les entrées ont expiré** est
//! fermée ([`IpDecision::Denied`]). Raisons :
//! - une organisation est créée à chaud par la console (Better Auth) avec une liste vide ; « vide =
//!   tout refusé » enfermerait son propriétaire dehors avant qu'il puisse saisir la première entrée,
//!   et ferait de la CLI (E8) le passage obligé de chaque création de client ;
//! - l'expiration, elle, est silencieuse : si la dernière entrée qui expire rouvrait la console, la
//!   restriction disparaîtrait sans que personne n'agisse — exactement la dérive que R11 décrit
//!   (« on croit être protégé »). Une liste qui a existé échoue donc **fermée** ;
//! - vider une liste est un acte explicite : chaque suppression est auditée nominativement (S8,
//!   R11 contre-mesure 4), et la console doit afficher « non restreinte » en clair.

use std::net::IpAddr;
use std::str::FromStr;

pub use ipnet::IpNet;
use time::OffsetDateTime;

/// Proxys inverses déclarés de confiance (configuration `RMM_TRUSTED_PROXIES`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies(Vec<IpNet>);

impl TrustedProxies {
    pub fn new(networks: Vec<IpNet>) -> Self {
        Self(networks)
    }

    /// Lit une liste séparée par des virgules d'adresses ou de CIDR. Vide : aucun proxy de confiance.
    pub fn parse(list: &str) -> Result<Self, InvalidCidr> {
        list.split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(parse_cidr)
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        self.0.iter().any(|net| net.contains(&ip))
    }

    pub fn networks(&self) -> &[IpNet] {
        &self.0
    }
}

/// CIDR refusé : syntaxe invalide, ou bits d'hôte non nuls (`10.0.0.1/24`, sans doute une erreur de
/// saisie : on ne la corrige pas en silence).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("CIDR invalide : {0:?} (attendu : 10.0.0.0/24, 2001:db8::/32 ou une adresse seule)")]
pub struct InvalidCidr(pub String);

/// Lit un CIDR strict. Une adresse seule vaut `/32` (IPv4) ou `/128` (IPv6).
pub fn parse_cidr(text: &str) -> Result<IpNet, InvalidCidr> {
    let text = text.trim();
    let invalid = || InvalidCidr(text.to_owned());
    if let Ok(ip) = IpAddr::from_str(text) {
        let ip = ip.to_canonical();
        let host_prefix = if ip.is_ipv4() { 32 } else { 128 };
        return IpNet::new(ip, host_prefix).map_err(|_| invalid());
    }
    let net = IpNet::from_str(text).map_err(|_| invalid())?;
    if net != net.trunc() {
        return Err(invalid());
    }
    Ok(net)
}

/// Le `X-Forwarded-For` reçu d'un proxy de confiance est illisible : la requête est à rejeter (on ne
/// devine pas l'IP du client).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("en-tête X-Forwarded-For illisible")]
pub struct MalformedForwardedFor;

/// IP du client.
///
/// - `peer` : adresse du pair TCP ;
/// - `forwarded_for` : valeurs des en-têtes `X-Forwarded-For` reçus, dans l'ordre (plusieurs
///   en-têtes valent une liste concaténée) ;
/// - `trusted` : proxys déclarés de confiance.
///
/// Si le pair n'est pas un proxy de confiance, c'est lui le client et l'en-tête est ignoré (un client
/// direct ne peut rien y déclarer). Sinon, on remonte la chaîne de droite à gauche et on rend la
/// première adresse qui n'est pas un proxy de confiance ; si toutes le sont, la plus à gauche ; sans
/// en-tête, le proxy lui-même.
pub fn client_ip(
    peer: IpAddr,
    forwarded_for: &[&str],
    trusted: &TrustedProxies,
) -> Result<IpAddr, MalformedForwardedFor> {
    let peer = peer.to_canonical();
    if !trusted.contains(peer) {
        return Ok(peer);
    }
    let joined = forwarded_for.join(",");
    if joined.trim().is_empty() {
        return Ok(peer);
    }
    let mut client = peer;
    for hop in joined.split(',').rev() {
        let ip = parse_hop(hop)?;
        client = ip;
        if !trusted.contains(ip) {
            return Ok(ip);
        }
    }
    Ok(client)
}

/// Une entrée de la chaîne : adresse seule, `[v6]`, `[v6]:port` ou `v4:port`.
fn parse_hop(hop: &str) -> Result<IpAddr, MalformedForwardedFor> {
    let hop = hop.trim();
    if let Ok(ip) = IpAddr::from_str(hop) {
        return Ok(ip.to_canonical());
    }
    if let Some(rest) = hop.strip_prefix('[') {
        let (inside, after) = rest.split_once(']').ok_or(MalformedForwardedFor)?;
        if !(after.is_empty() || is_port_suffix(after)) {
            return Err(MalformedForwardedFor);
        }
        return IpAddr::from_str(inside)
            .map(|ip| ip.to_canonical())
            .map_err(|_| MalformedForwardedFor);
    }
    if let Some((addr, port)) = hop.split_once(':')
        && is_port_suffix(&format!(":{port}"))
        && let Ok(ip) = std::net::Ipv4Addr::from_str(addr)
    {
        return Ok(IpAddr::V4(ip));
    }
    Err(MalformedForwardedFor)
}

fn is_port_suffix(text: &str) -> bool {
    text.strip_prefix(':').is_some_and(|port| {
        !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Entrée d'une liste d'IP, telle que l'évaluation en a besoin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowEntry {
    pub cidr: IpNet,
    pub expires_at: Option<OffsetDateTime>,
}

impl AllowEntry {
    pub fn is_active(&self, now: OffsetDateTime) -> bool {
        self.expires_at.is_none_or(|at| at > now)
    }
}

/// Décision du filtrage par IP (seconde application, dans le service : annexe C.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpDecision {
    /// L'organisation n'a aucune entrée : pas de restriction (voir la documentation du module).
    Unrestricted,
    /// Une entrée active contient l'IP.
    Allowed,
    /// La liste existe et aucune entrée active ne contient l'IP (y compris : toutes expirées).
    Denied,
}

impl IpDecision {
    pub fn permits(self) -> bool {
        matches!(self, Self::Unrestricted | Self::Allowed)
    }
}

/// Confronte `ip` à la liste d'une organisation.
pub fn evaluate_allowlist(entries: &[AllowEntry], ip: IpAddr, now: OffsetDateTime) -> IpDecision {
    if entries.is_empty() {
        return IpDecision::Unrestricted;
    }
    let ip = ip.to_canonical();
    if entries
        .iter()
        .any(|entry| entry.is_active(now) && entry.cidr.contains(&ip))
    {
        IpDecision::Allowed
    } else {
        IpDecision::Denied
    }
}

/// Une entrée qui ouvre tout (`0.0.0.0/0`, `::/0`) : permise, mais signalée dans l'audit (R11).
pub fn is_catch_all(cidr: &IpNet) -> bool {
    cidr.prefix_len() == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("adresse de test")
    }

    fn proxies(list: &str) -> TrustedProxies {
        TrustedProxies::parse(list).expect("liste de test")
    }

    #[test]
    fn un_client_direct_qui_forge_x_forwarded_for_est_ignore() {
        let trusted = proxies("10.0.0.10");
        let got = client_ip(ip("203.0.113.7"), &["198.51.100.1"], &trusted);
        assert_eq!(got, Ok(ip("203.0.113.7")));
    }

    #[test]
    fn sans_proxy_de_confiance_l_en_tete_n_est_jamais_lu() {
        let got = client_ip(
            ip("10.0.0.10"),
            &["198.51.100.1"],
            &TrustedProxies::default(),
        );
        assert_eq!(got, Ok(ip("10.0.0.10")));
    }

    #[test]
    fn derriere_un_proxy_de_confiance_on_prend_le_dernier_saut() {
        let trusted = proxies("10.0.0.10");
        let got = client_ip(ip("10.0.0.10"), &["203.0.113.7"], &trusted);
        assert_eq!(got, Ok(ip("203.0.113.7")));
    }

    #[test]
    fn une_ip_forgee_a_gauche_par_le_client_est_ignoree() {
        // Le client envoie « X-Forwarded-For: 198.51.100.1 » (IP listée), le proxy ajoute la vraie.
        let trusted = proxies("10.0.0.10");
        let got = client_ip(ip("10.0.0.10"), &["198.51.100.1, 203.0.113.7"], &trusted);
        assert_eq!(got, Ok(ip("203.0.113.7")));
    }

    #[test]
    fn une_chaine_de_proxys_de_confiance_est_remontee() {
        let trusted = proxies("10.0.0.0/24, 192.168.1.1");
        let got = client_ip(
            ip("10.0.0.10"),
            &["198.51.100.1, 203.0.113.7", "192.168.1.1, 10.0.0.11"],
            &trusted,
        );
        assert_eq!(got, Ok(ip("203.0.113.7")));
    }

    #[test]
    fn si_tous_les_sauts_sont_de_confiance_on_prend_le_plus_a_gauche() {
        let trusted = proxies("10.0.0.0/24");
        let got = client_ip(ip("10.0.0.10"), &["10.0.0.5, 10.0.0.11"], &trusted);
        assert_eq!(got, Ok(ip("10.0.0.5")));
        assert_eq!(
            client_ip(ip("10.0.0.10"), &[], &trusted),
            Ok(ip("10.0.0.10"))
        );
        assert_eq!(
            client_ip(ip("10.0.0.10"), &[" "], &trusted),
            Ok(ip("10.0.0.10"))
        );
    }

    #[test]
    fn ipv6_et_adresses_avec_port_sont_lues() {
        let trusted = proxies("2001:db8::/64");
        let got = client_ip(ip("2001:db8::1"), &["2001:db8:ffff::7"], &trusted);
        assert_eq!(got, Ok(ip("2001:db8:ffff::7")));
        let got = client_ip(ip("2001:db8::1"), &["[2001:db8:ffff::8]:4711"], &trusted);
        assert_eq!(got, Ok(ip("2001:db8:ffff::8")));
        let got = client_ip(ip("2001:db8::1"), &["203.0.113.9:443"], &trusted);
        assert_eq!(got, Ok(ip("203.0.113.9")));
    }

    /// Valeur de `RMM_TRUSTED_PROXIES` du déploiement Compose en double pile (issue #9) : les deux
    /// adresses fixes de Caddy, et elles seules (docker-compose.yml, compose-hardening.spec.ts).
    #[test]
    fn proxys_du_compose_en_double_pile_caddy_seul_en_ipv4_et_en_ipv6() {
        let trusted = proxies("172.30.0.10/32,fd72:6d6d:0:0::10/128");
        for caddy in ["172.30.0.10", "fd72:6d6d::10", "::ffff:172.30.0.10"] {
            assert!(trusted.contains(ip(caddy)), "{caddy}");
            assert_eq!(
                client_ip(ip(caddy), &["2001:db8::7"], &trusted),
                Ok(ip("2001:db8::7")),
                "{caddy}"
            );
        }
        // Passerelles du pont (docker-proxy) et autres conteneurs : ni de confiance, ni lus.
        for other in [
            "fd72:6d6d::1",
            "fd72:6d6d::30",
            "172.30.0.1",
            "fd72:6d6d::10:1",
        ] {
            assert!(!trusted.contains(ip(other)), "{other}");
            assert_eq!(
                client_ip(ip(other), &["2001:db8::7"], &trusted),
                Ok(ip(other)),
                "{other}"
            );
        }
    }

    #[test]
    fn une_ipv4_vue_en_ipv6_mappee_est_ramenee_en_ipv4() {
        let trusted = proxies("10.0.0.10");
        let got = client_ip(ip("::ffff:10.0.0.10"), &["::ffff:203.0.113.7"], &trusted);
        assert_eq!(got, Ok(ip("203.0.113.7")));
    }

    #[test]
    fn un_en_tete_illisible_venant_d_un_proxy_est_une_erreur() {
        let trusted = proxies("10.0.0.10");
        for bad in ["nimporte", "203.0.113.7,,", "[2001:db8::1", "1.2.3.4:http"] {
            assert_eq!(
                client_ip(ip("10.0.0.10"), &[bad], &trusted),
                Err(MalformedForwardedFor),
                "{bad}"
            );
        }
    }

    #[test]
    fn les_cidr_sont_valides_strictement() {
        assert_eq!(
            parse_cidr("10.0.0.0/24").map(|n| n.to_string()),
            Ok("10.0.0.0/24".into())
        );
        assert_eq!(
            parse_cidr("203.0.113.7").map(|n| n.to_string()),
            Ok("203.0.113.7/32".into())
        );
        assert_eq!(
            parse_cidr("2001:db8::/32").map(|n| n.to_string()),
            Ok("2001:db8::/32".into())
        );
        assert!(parse_cidr("10.0.0.1/24").is_err());
        assert!(parse_cidr("10.0.0.0/33").is_err());
        assert!(parse_cidr("exemple.fr").is_err());
        assert!(parse_cidr("").is_err());
        assert!(is_catch_all(&parse_cidr("0.0.0.0/0").expect("cidr")));
        assert!(!is_catch_all(&parse_cidr("10.0.0.0/8").expect("cidr")));
    }

    fn entry(cidr: &str, expires_at: Option<OffsetDateTime>) -> AllowEntry {
        AllowEntry {
            cidr: parse_cidr(cidr).expect("cidr"),
            expires_at,
        }
    }

    #[test]
    fn une_liste_vide_ne_restreint_pas() {
        let now = OffsetDateTime::now_utc();
        assert_eq!(
            evaluate_allowlist(&[], ip("203.0.113.7"), now),
            IpDecision::Unrestricted
        );
    }

    #[test]
    fn une_ip_listee_passe_une_autre_est_refusee() {
        let now = OffsetDateTime::now_utc();
        let list = [entry("198.51.100.0/24", None), entry("2001:db8::/32", None)];
        assert_eq!(
            evaluate_allowlist(&list, ip("198.51.100.20"), now),
            IpDecision::Allowed
        );
        assert_eq!(
            evaluate_allowlist(&list, ip("2001:db8::5"), now),
            IpDecision::Allowed
        );
        assert_eq!(
            evaluate_allowlist(&list, ip("::ffff:198.51.100.20"), now),
            IpDecision::Allowed
        );
        assert_eq!(
            evaluate_allowlist(&list, ip("203.0.113.7"), now),
            IpDecision::Denied
        );
    }

    #[test]
    fn une_liste_dont_toutes_les_entrees_ont_expire_ferme_la_console() {
        let now = OffsetDateTime::now_utc();
        let list = [entry("198.51.100.0/24", Some(now - Duration::hours(1)))];
        assert_eq!(
            evaluate_allowlist(&list, ip("198.51.100.20"), now),
            IpDecision::Denied
        );
        let list = [entry("198.51.100.0/24", Some(now + Duration::hours(1)))];
        assert_eq!(
            evaluate_allowlist(&list, ip("198.51.100.20"), now),
            IpDecision::Allowed
        );
    }

    /// S14 de bout en bout : IP non listée + XFF forgé pointant une IP listée → rejet.
    #[test]
    fn s14_un_xff_forge_pointant_une_ip_listee_est_rejete() {
        let now = OffsetDateTime::now_utc();
        let list = [entry("198.51.100.0/24", None)];
        let trusted = proxies("10.0.0.10");
        // Client direct (sans proxy) :
        let client = client_ip(ip("203.0.113.7"), &["198.51.100.20"], &trusted).expect("ip");
        assert!(!evaluate_allowlist(&list, client, now).permits());
        // Derrière le proxy de confiance, l'en-tête forgé est à gauche de la vraie IP :
        let client =
            client_ip(ip("10.0.0.10"), &["198.51.100.20, 203.0.113.7"], &trusted).expect("ip");
        assert!(!evaluate_allowlist(&list, client, now).permits());
    }
}
