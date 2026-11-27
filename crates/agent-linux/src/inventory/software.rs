//! Paquets installés, rendus comme « logiciels installés » (lot 1).
//!
//! - Debian, Ubuntu : `/var/lib/dpkg/status` est lu directement (format texte stable de dpkg) ;
//! - Rocky, AlmaLinux : la base RPM (SQLite) n'a pas de format texte, on interroge `rpm -qa` avec un
//!   format de sortie fixe, séparé par des tabulations.
//!
//! La liste est bornée à [`MAX_PACKAGES`] entrées pour rester loin de la taille maximale d'une trame
//! de contrôle.

use std::path::Path;
use std::process::{Command, Stdio};

use rmm_protocol::inventory::InstalledSoftware;
use time::OffsetDateTime;
use time::macros::format_description;

/// Au-delà, la liste est tronquée (et la troncature journalisée).
pub const MAX_PACKAGES: usize = 20_000;
const DPKG_STATUS: &str = "/var/lib/dpkg/status";
/// Format de `rpm -qa` : nom, époque, version, révision, éditeur, date d'installation (epoch).
const RPM_QUERY_FORMAT: &str =
    "%{NAME}\\t%{EPOCHNUM}\\t%{VERSION}\\t%{RELEASE}\\t%{VENDOR}\\t%{INSTALLTIME}\\n";

/// Paquets installés du poste, triés par nom.
pub fn installed() -> Result<Vec<InstalledSoftware>, String> {
    let mut packages = if Path::new(DPKG_STATUS).exists() {
        let text = std::fs::read_to_string(DPKG_STATUS)
            .map_err(|error| format!("{DPKG_STATUS} illisible : {error}"))?;
        parse_dpkg_status(&text)
    } else if let Some(rpm) = find_program("rpm") {
        let output = Command::new(rpm)
            .args(["-qa", "--queryformat", RPM_QUERY_FORMAT])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|error| format!("rpm -qa impossible : {error}"))?;
        if !output.status.success() {
            return Err(format!("rpm -qa a échoué ({})", output.status));
        }
        parse_rpm_query(&String::from_utf8_lossy(&output.stdout))
    } else {
        tracing::info!("ni dpkg ni rpm : aucun paquet inventorié");
        Vec::new()
    };
    packages.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.version.cmp(&b.version)));
    packages.dedup();
    if packages.len() > MAX_PACKAGES {
        tracing::warn!(
            total = packages.len(),
            "liste des paquets tronquée à {MAX_PACKAGES}"
        );
        packages.truncate(MAX_PACKAGES);
    }
    Ok(packages)
}

/// Premier exécutable trouvé dans les répertoires système.
pub fn find_program(name: &str) -> Option<std::path::PathBuf> {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
        .iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|path| path.is_file())
}

/// Paquets à l'état `install ok installed` de `/var/lib/dpkg/status`.
pub fn parse_dpkg_status(text: &str) -> Vec<InstalledSoftware> {
    let mut packages = Vec::new();
    for paragraph in text.split("\n\n") {
        let mut name = None;
        let mut version = None;
        let mut maintainer = None;
        let mut installed = false;
        for line in paragraph.lines() {
            // Les lignes de continuation (description longue…) commencent par une espace.
            if line.starts_with([' ', '\t']) {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key {
                "Package" => name = Some(value.to_owned()),
                "Version" => version = Some(value.to_owned()),
                "Maintainer" => maintainer = Some(publisher(value)),
                "Status" => installed = value.ends_with(" installed"),
                _ => {}
            }
        }
        if let (Some(name), true) = (name, installed) {
            packages.push(InstalledSoftware {
                name,
                version,
                publisher: maintainer.filter(|text| !text.is_empty()),
                install_date: None,
            });
        }
    }
    packages
}

/// Nom du mainteneur sans son adresse (`Debian Foo Team <x@y>` → `Debian Foo Team`).
fn publisher(maintainer: &str) -> String {
    maintainer
        .split('<')
        .next()
        .unwrap_or(maintainer)
        .trim()
        .to_owned()
}

/// Sortie de `rpm -qa --queryformat` ([`RPM_QUERY_FORMAT`]). Les clés publiques importées
/// (`gpg-pubkey`) ne sont pas des logiciels.
pub fn parse_rpm_query(text: &str) -> Vec<InstalledSoftware> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [name, epoch, version, release, vendor, installed_at] = fields.as_slice() else {
                return None;
            };
            if name.is_empty() || *name == "gpg-pubkey" {
                return None;
            }
            let version = match *epoch {
                "" | "0" => format!("{version}-{release}"),
                epoch => format!("{epoch}:{version}-{release}"),
            };
            Some(InstalledSoftware {
                name: (*name).to_owned(),
                version: Some(version),
                publisher: Some((*vendor).to_owned())
                    .filter(|vendor| !vendor.is_empty() && vendor != "(none)"),
                install_date: installed_at
                    .parse::<i64>()
                    .ok()
                    .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok())
                    .and_then(|date| {
                        date.format(format_description!("[year]-[month]-[day]"))
                            .ok()
                    }),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = "\
Package: bash
Status: install ok installed
Priority: required
Maintainer: Matthias Klose <doko@debian.org>
Architecture: amd64
Version: 5.2.15-2+b7
Description: GNU Bourne Again SHell
 Bash is an sh-compatible command language interpreter.
 Package: pas-un-paquet

Package: ancien
Status: deinstall ok config-files
Version: 1.0

Package: rmm-agent
Status: install ok installed
Maintainer: Aidalinfo
Version: 0.1.0
";

    #[test]
    fn dpkg_rend_les_paquets_installes_seulement() {
        let packages = parse_dpkg_status(STATUS);
        assert_eq!(packages.len(), 2, "{packages:?}");
        assert_eq!(packages[0].name, "bash");
        assert_eq!(packages[0].version.as_deref(), Some("5.2.15-2+b7"));
        assert_eq!(packages[0].publisher.as_deref(), Some("Matthias Klose"));
        assert_eq!(packages[1].name, "rmm-agent");
    }

    #[test]
    fn rpm_rend_version_epoque_editeur_et_date() {
        let text = "bash\t0\t5.1.8\t9.el9\tRocky Enterprise Software Foundation\t1764150000\n\
                    gpg-pubkey\t0\t350d275d\t6279464b\t(none)\t1764150000\n\
                    openssl\t1\t3.2.2\t6.el9_5\t(none)\tx\n\
                    ligne invalide\n";
        let packages = parse_rpm_query(text);
        assert_eq!(packages.len(), 2, "{packages:?}");
        assert_eq!(packages[0].version.as_deref(), Some("5.1.8-9.el9"));
        assert_eq!(
            packages[0].publisher.as_deref(),
            Some("Rocky Enterprise Software Foundation")
        );
        assert_eq!(packages[0].install_date.as_deref(), Some("2025-11-26"));
        assert_eq!(packages[1].version.as_deref(), Some("1:3.2.2-6.el9_5"));
        assert_eq!(packages[1].publisher, None);
        assert_eq!(packages[1].install_date, None);
    }
}
