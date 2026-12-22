//! Collecte de l'inventaire (Windows). Une source illisible n'empêche pas les autres : seul le nom
//! du poste et l'OS sont indispensables.

use std::collections::BTreeSet;
use std::time::Duration;

use rmm_protocol::handshake::OsFamily;
use rmm_protocol::inventory::{
    DiskInfo, HardwareInfo, InstalledSoftware, Inventory, NetworkInterface, OsInfo,
};
use time::OffsetDateTime;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::NetManagement::{
    NERR_Success, NETSETUP_JOIN_STATUS, NetApiBufferFree, NetGetJoinInformation,
    NetSetupDomainName, NetSetupWorkgroupName,
};
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
};
use windows::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTS_INFO_CLASS, WTSDomainName, WTSFreeMemory,
    WTSQuerySessionInformationW, WTSUserName,
};
use windows::Win32::System::SystemInformation::{
    ComputerNamePhysicalDnsHostname, GetComputerNameExW, GetLogicalProcessorInformationEx,
    GetSystemFirmwareTable, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX, RSMB,
    RelationProcessorCore,
};
use windows::core::{PCWSTR, PWSTR};

use super::registry::{Key, View};
use super::software::{UninstallEntry, ViewRead, software_from_views};
use super::{
    boot_time, cpu_topology, current_arch, format_mac, os_build, os_name, os_version,
    parse_sockaddr, qualified_user, read_or_default, smbios,
};
use crate::SystemError;
use crate::wide::{from_wide, split_multi, to_wide};

const CURRENT_VERSION_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const UNINSTALL_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const CPU_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
/// `GetDriveTypeW` : disque fixe (`DRIVE_FIXED`).
const DRIVE_FIXED: u32 = 3;

/// Inventaire complet du poste.
pub fn collect() -> Result<Inventory, SystemError> {
    let arch = current_arch().ok_or_else(|| {
        SystemError::other(
            "inventaire",
            format!("architecture {} inconnue", std::env::consts::ARCH),
        )
    })?;
    let now = OffsetDateTime::now_utc();
    // SAFETY : fonction sans paramètre.
    let uptime = Duration::from_millis(unsafe { GetTickCount64() });
    Ok(Inventory {
        collected_at: now,
        hostname: hostname()?,
        domain: read_or_default("domaine", domain()),
        os: os_info(arch)?,
        hardware: hardware(),
        disks: read_or_default("disques", disks()),
        network: read_or_default("interfaces réseau", network()),
        logged_on_users: read_or_default("sessions", logged_on_users()),
        boot_time: boot_time(now, uptime),
        software: software(),
        mobile: None,
    })
}

/// Nom du poste et description de l'OS, sans la collecte complète (annoncés à chaque connexion).
pub fn describe() -> Result<(String, OsInfo), SystemError> {
    let arch = current_arch().ok_or_else(|| {
        SystemError::other(
            "inventaire",
            format!("architecture {} inconnue", std::env::consts::ARCH),
        )
    })?;
    Ok((hostname()?, os_info(arch)?))
}

/// Nom DNS du poste (sans domaine).
pub fn hostname() -> Result<String, SystemError> {
    let mut size = 0u32;
    // SAFETY : premier appel pour la taille (échec attendu, `size` renseigné).
    let sizing = unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, None, &mut size) };
    if size == 0 {
        return Err(match sizing {
            Err(error) => SystemError::from_windows("GetComputerNameExW", &error),
            Ok(()) => SystemError::other("GetComputerNameExW", "nom vide"),
        });
    }
    let mut buffer = vec![0u16; size as usize + 1];
    let mut len = buffer.len() as u32;
    // SAFETY : tampon local de `len` caractères.
    unsafe {
        GetComputerNameExW(
            ComputerNamePhysicalDnsHostname,
            Some(PWSTR::from_raw(buffer.as_mut_ptr())),
            &mut len,
        )
    }
    .map_err(|error| SystemError::from_windows("GetComputerNameExW", &error))?;
    Ok(from_wide(&buffer[..(len as usize).min(buffer.len())]))
}

/// Domaine Active Directory ou groupe de travail.
fn domain() -> Result<Option<String>, SystemError> {
    let mut name = PWSTR::null();
    let mut status = NETSETUP_JOIN_STATUS::default();
    // SAFETY : poste local ; le nom rendu est libéré par `NetApiBufferFree` ci-dessous.
    let result = unsafe { NetGetJoinInformation(PCWSTR::null(), &mut name, &mut status) };
    if result != NERR_Success {
        return Err(SystemError::from_win32("NetGetJoinInformation", result));
    }
    if name.is_null() {
        return Ok(None);
    }
    // SAFETY : chaîne terminée par un zéro rendue par le système.
    let text = unsafe { name.to_string() }.ok();
    // SAFETY : tampon alloué par NetGetJoinInformation, libéré une seule fois.
    unsafe { NetApiBufferFree(Some(name.0.cast_const().cast())) };
    let joined = status == NetSetupDomainName || status == NetSetupWorkgroupName;
    Ok(text.filter(|text| joined && !text.trim().is_empty()))
}

fn os_info(arch: rmm_protocol::handshake::Arch) -> Result<OsInfo, SystemError> {
    let key = Key::local_machine(CURRENT_VERSION_KEY, View::Bits64)?.ok_or_else(|| {
        SystemError::other(
            "RegOpenKeyExW",
            format!("clé {CURRENT_VERSION_KEY} absente"),
        )
    })?;
    let current_build = key
        .string("CurrentBuild")
        .or_else(|| key.string("CurrentBuildNumber"))
        .unwrap_or_default();
    let build_number = current_build.trim().parse::<u32>().unwrap_or(0);
    Ok(OsInfo {
        family: OsFamily::Windows,
        name: os_name(&key.string("ProductName").unwrap_or_default(), build_number),
        version: os_version(
            key.string("DisplayVersion").as_deref(),
            key.string("ReleaseId").as_deref(),
        ),
        build: os_build(&current_build, key.dword("UBR")),
        arch,
    })
}

fn hardware() -> Option<HardwareInfo> {
    let system = read_or_default("table SMBIOS", smbios_table().map(Some))
        .and_then(|raw| smbios::system_info(&raw))
        .unwrap_or_default();
    let cpu_model = read_or_default("processeur", Key::local_machine(CPU_KEY, View::Bits64))
        .and_then(|key| key.string("ProcessorNameString"))
        .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    let (cpu_cores, cpu_threads) = read_or_default(
        "cœurs du processeur",
        processor_buffer().map(|buffer| cpu_topology(&buffer)),
    );
    Some(HardwareInfo {
        manufacturer: system.manufacturer,
        model: system.product,
        serial_number: system.serial_number,
        cpu_model,
        cpu_cores,
        cpu_threads,
        memory_bytes: read_or_default("mémoire", total_memory()),
    })
}

fn smbios_table() -> Result<Vec<u8>, SystemError> {
    // SAFETY : premier appel pour la taille.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    if size == 0 {
        return Err(SystemError::last("GetSystemFirmwareTable"));
    }
    let mut buffer = vec![0u8; size as usize];
    // SAFETY : tampon local de `size` octets.
    let written = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut buffer)) };
    if written == 0 {
        return Err(SystemError::last("GetSystemFirmwareTable"));
    }
    if written > size {
        return Err(SystemError::other(
            "GetSystemFirmwareTable",
            "taille de la table instable",
        ));
    }
    buffer.truncate(written as usize);
    Ok(buffer)
}

fn processor_buffer() -> Result<Vec<u8>, SystemError> {
    let mut len = 0u32;
    // SAFETY : premier appel pour la taille (échec attendu).
    let sizing = unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len) };
    if len == 0 {
        return Err(match sizing {
            Err(error) => SystemError::from_windows("GetLogicalProcessorInformationEx", &error),
            Ok(()) => SystemError::other("GetLogicalProcessorInformationEx", "liste vide"),
        });
    }
    // Tampon aligné sur 8 octets (la structure contient des champs 64 bits).
    let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY : tampon d'au moins `len` octets.
    unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(buffer.as_mut_ptr().cast()),
            &mut len,
        )
    }
    .map_err(|error| SystemError::from_windows("GetLogicalProcessorInformationEx", &error))?;
    let bytes: Vec<u8> = buffer.iter().flat_map(|word| word.to_le_bytes()).collect();
    Ok(bytes[..(len as usize).min(bytes.len())].to_vec())
}

fn total_memory() -> Result<u64, SystemError> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY : structure locale, `dwLength` renseigné.
    unsafe { GlobalMemoryStatusEx(&mut status) }
        .map_err(|error| SystemError::from_windows("GlobalMemoryStatusEx", &error))?;
    Ok(status.ullTotalPhys)
}

fn disks() -> Result<Vec<DiskInfo>, SystemError> {
    // SAFETY : premier appel pour la taille.
    let needed = unsafe { GetLogicalDriveStringsW(None) };
    if needed == 0 {
        return Err(SystemError::last("GetLogicalDriveStringsW"));
    }
    let mut buffer = vec![0u16; needed as usize + 1];
    // SAFETY : tampon local.
    let written = unsafe { GetLogicalDriveStringsW(Some(&mut buffer)) } as usize;
    if written == 0 {
        return Err(SystemError::last("GetLogicalDriveStringsW"));
    }
    Ok(split_multi(&buffer[..written.min(buffer.len())])
        .into_iter()
        .filter_map(|root| read_or_default("disque", disk(&root)))
        .collect())
}

/// Disque fixe `root` ; `None` pour un autre type de lecteur.
fn disk(root: &str) -> Result<Option<DiskInfo>, SystemError> {
    let wide = to_wide(root);
    let root_ptr = PCWSTR::from_raw(wide.as_ptr());
    // SAFETY : chaîne terminée par un zéro, vivante pendant les appels ci-dessous.
    if unsafe { GetDriveTypeW(root_ptr) } != DRIVE_FIXED {
        return Ok(None);
    }
    let mut total = 0u64;
    let mut free = 0u64;
    // SAFETY : sorties locales.
    unsafe { GetDiskFreeSpaceExW(root_ptr, None, Some(&mut total), Some(&mut free)) }
        .map_err(|error| SystemError::from_windows("GetDiskFreeSpaceExW", &error))?;
    let mut name = [0u16; 64];
    // SAFETY : tampon local ; autres sorties absentes.
    let file_system =
        unsafe { GetVolumeInformationW(root_ptr, None, None, None, None, Some(&mut name)) }
            .ok()
            .map(|()| from_wide(&name))
            .filter(|name| !name.is_empty());
    Ok(Some(DiskInfo {
        mount_point: root.trim_end_matches('\\').to_owned(),
        file_system,
        total_bytes: total,
        free_bytes: free,
    }))
}

/// Interfaces réseau actives et leurs adresses.
pub fn network() -> Result<Vec<NetworkInterface>, SystemError> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    for _ in 0..4 {
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY : tampon aligné d'au moins `size` octets.
        let status = unsafe {
            GetAdaptersAddresses(u32::from(AF_UNSPEC.0), flags, None, Some(first), &mut size)
        };
        if status == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if status != ERROR_SUCCESS.0 {
            return Err(SystemError::from_win32("GetAdaptersAddresses", status));
        }
        // SAFETY : liste chaînée rendue par le système dans `buffer`, vivant jusqu'à la fin de la
        // lecture.
        return Ok(unsafe { read_adapters(first) });
    }
    Err(SystemError::other(
        "GetAdaptersAddresses",
        "liste des interfaces instable",
    ))
}

/// Parcourt la liste chaînée des interfaces.
///
/// # Safety
/// `first` pointe une liste valide rendue par `GetAdaptersAddresses`, vivante pendant l'appel.
unsafe fn read_adapters(first: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<NetworkInterface> {
    let mut interfaces = Vec::new();
    let mut current = first;
    while !current.is_null() {
        // SAFETY : élément de la liste (contrat de la fonction).
        let adapter = unsafe { &*current };
        current = adapter.Next;
        if adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }
        // SAFETY : chaîne terminée par un zéro rendue par le système.
        let name = unsafe { adapter.FriendlyName.to_string() }.unwrap_or_default();
        let mac_len = (adapter.PhysicalAddressLength as usize).min(adapter.PhysicalAddress.len());
        let mut addresses = Vec::new();
        let mut unicast = adapter.FirstUnicastAddress;
        while !unicast.is_null() {
            // SAFETY : élément de la liste des adresses (contrat de la fonction).
            let entry = unsafe { &*unicast };
            unicast = entry.Next;
            let socket = &entry.Address;
            let Ok(len) = usize::try_from(socket.iSockaddrLength) else {
                continue;
            };
            if socket.lpSockaddr.is_null() || len == 0 {
                continue;
            }
            // SAFETY : structure `SOCKADDR_*` de `len` octets rendue par le système.
            let bytes = unsafe { std::slice::from_raw_parts(socket.lpSockaddr.cast::<u8>(), len) };
            if let Some(address) = parse_sockaddr(bytes) {
                addresses.push(address);
            }
        }
        interfaces.push(NetworkInterface {
            name,
            mac_address: format_mac(&adapter.PhysicalAddress[..mac_len]),
            addresses,
        });
    }
    interfaces
}

/// Utilisateurs des sessions ouvertes (actives ou déconnectées), `DOMAINE\nom`, sans doublon.
fn logged_on_users() -> Result<Vec<String>, SystemError> {
    let mut users = BTreeSet::new();
    for (session, _) in crate::exec::try_sessions()? {
        let user = session_text(session, WTSUserName).unwrap_or_default();
        let domain = session_text(session, WTSDomainName).unwrap_or_default();
        if let Some(name) = qualified_user(&domain, &user) {
            users.insert(name);
        }
    }
    Ok(users.into_iter().collect())
}

fn session_text(session: u32, class: WTS_INFO_CLASS) -> Option<String> {
    let mut buffer = PWSTR::null();
    let mut bytes = 0u32;
    // SAFETY : sorties locales ; le tampon rendu est libéré par `WTSFreeMemory` ci-dessous.
    unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session,
            class,
            &mut buffer,
            &mut bytes,
        )
    }
    .ok()?;
    if buffer.is_null() {
        return None;
    }
    // SAFETY : chaîne terminée par un zéro rendue par le système.
    let text = unsafe { buffer.to_string() }.ok();
    // SAFETY : tampon alloué par WTSQuerySessionInformationW, libéré une seule fois.
    unsafe { WTSFreeMemory(buffer.0.cast()) };
    text
}

/// Logiciels des vues 64 et 32 bits du registre. Ce qui n'a pas pu être lu est journalisé, avec son
/// code et sans nom de logiciel.
fn software() -> Vec<InstalledSoftware> {
    let (list, failures) = software_from_views([
        ("64 bits", uninstall_view(View::Bits64)),
        ("32 bits", uninstall_view(View::Bits32)),
    ]);
    for failure in failures {
        tracing::warn!(
            view = failure.view,
            unreadable = failure.unreadable,
            error = %failure.error,
            "logiciels installés : lecture du registre en échec"
        );
    }
    tracing::info!(count = list.len(), "logiciels installés relevés");
    list
}

/// Entrées `Uninstall` d'une vue ; une clé absente donne une lecture vide.
fn uninstall_view(view: View) -> Result<ViewRead, SystemError> {
    let Some(root) = Key::local_machine(UNINSTALL_KEY, view)? else {
        return Ok(ViewRead::default());
    };
    let (names, interrupted) = root.subkey_names();
    let entries = names
        .iter()
        // Sous-clé retirée entre-temps (désinstallation) : ce n'est pas un échec.
        .filter_map(|name| root.open(name).transpose())
        .map(|opened| opened.map(|key| uninstall_entry(&key)))
        .collect();
    Ok(ViewRead {
        entries,
        interrupted,
    })
}

fn uninstall_entry(key: &Key) -> UninstallEntry {
    UninstallEntry {
        display_name: key.string("DisplayName"),
        display_version: key.string("DisplayVersion"),
        publisher: key.string("Publisher"),
        install_date: key.string("InstallDate"),
        system_component: key.dword("SystemComponent"),
        parent_key_name: key.string("ParentKeyName"),
        release_type: key.string("ReleaseType"),
    }
}
