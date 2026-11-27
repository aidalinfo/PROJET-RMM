//! Interfaces réseau, adresse MAC et adresses IP (`getifaddrs`).
//!
//! Même code que `rmm-agent-linux` : `getifaddrs` existe sur les deux systèmes, et la MAC vient de
//! l'adresse de lien (`AF_LINK` sous macOS, `AF_PACKET` sous Linux), que `nix` lit dans les deux cas.

use std::collections::BTreeMap;
use std::net::IpAddr;

use rmm_protocol::inventory::NetworkInterface;

/// Interfaces du poste, triées par nom. L'interface de bouclage est gardée (sans MAC).
pub fn interfaces() -> Result<Vec<NetworkInterface>, String> {
    let addresses = nix::ifaddrs::getifaddrs()
        .map_err(|error| format!("interfaces réseau illisibles : {error}"))?;
    let mut interfaces: BTreeMap<String, NetworkInterface> = BTreeMap::new();
    for entry in addresses {
        let interface = interfaces
            .entry(entry.interface_name.clone())
            .or_insert_with(|| NetworkInterface {
                name: entry.interface_name.clone(),
                mac_address: None,
                addresses: Vec::new(),
            });
        let Some(address) = entry.address else {
            continue;
        };
        if let Some(v4) = address.as_sockaddr_in() {
            interface.addresses.push(IpAddr::V4(v4.ip()));
        } else if let Some(v6) = address.as_sockaddr_in6() {
            interface.addresses.push(IpAddr::V6(v6.ip()));
        } else if let Some(link) = address.as_link_addr()
            && let Some(mac) = link.addr()
        {
            interface.mac_address = format_mac(mac);
        }
    }
    Ok(interfaces.into_values().collect())
}

/// `aa:bb:cc:dd:ee:ff` ; une adresse nulle (bouclage, tunnels) n'est pas une MAC.
fn format_mac(mac: [u8; 6]) -> Option<String> {
    (mac != [0u8; 6]).then(|| {
        mac.iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(":")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_mac_est_ecrite_en_minuscules_et_la_mac_nulle_ignoree() {
        assert_eq!(
            format_mac([0x02, 0x42, 0xAC, 0x11, 0x00, 0x02]).as_deref(),
            Some("02:42:ac:11:00:02")
        );
        assert_eq!(format_mac([0; 6]), None);
    }

    #[test]
    fn l_interface_de_bouclage_du_poste_est_listee() {
        let interfaces = interfaces().expect("interfaces");
        assert!(
            interfaces
                .iter()
                .flat_map(|interface| &interface.addresses)
                .any(IpAddr::is_loopback),
            "{interfaces:?}"
        );
    }
}
