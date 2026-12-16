//! Authentification du démon par l'assistant de bureau (#52).
//!
//! Le binaire de l'agent porte les autorisations TCC (enregistrement de l'écran, accessibilité) et
//! reste exécutable par le compte de l'utilisateur (l'assistant tourne sous ce compte, ADR 0019).
//! Tout programme de ce compte peut donc lancer `rmm-agent desktop-helper`. Pour qu'il n'emprunte
//! pas ces autorisations, l'assistant ne charge rien de TCC, ne capture et n'injecte rien tant
//! qu'il n'a pas prouvé que **son pair est le démon** :
//!
//! - le démon (root) relie l'assistant par une **paire de sockets Unix** (`socketpair`), dont une
//!   extrémité devient son entrée **et** sa sortie standard (`sudo` transmet les descripteurs 0 à 2) ;
//! - l'assistant lit les identifiants du pair de chacun des deux descripteurs (`getpeereid` sous
//!   macOS, `SO_PEERCRED` sous Linux pour les tests) : les deux doivent être des sockets Unix dont
//!   le pair a l'uid attendu ([`DAEMON_UID`]).
//!
//! Un tube, une FIFO, un fichier ou une paire de sockets créée par l'utilisateur sont refusés.
//! Le noyau fixe ces identifiants à la création de la paire : un processus de l'utilisateur ne peut
//! pas en obtenir une dont le pair est root. Reste un cas sans portée : deux sockets connectées à
//! un service root tiers ; l'assistant ne parlerait alors qu'à ce service, pas à l'appelant.
//!
//! Un contrôle du PID ou de l'uid du parent ne suffirait pas (le parent se choisit). Une injection
//! de code dans le binaire (`DYLD_INSERT_LIBRARIES`) contournerait cette garde : elle est fermée
//! par le *hardened runtime* de la signature (`build/agent-macos/sign.sh`, ADR 0033).

use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};

/// Uid du démon de l'agent (root).
pub const DAEMON_UID: u32 = 0;

/// Uid du pair de la socket Unix `fd` ; une erreur si `fd` n'est pas une socket Unix connectée.
pub fn peer_uid(fd: BorrowedFd<'_>) -> io::Result<u32> {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: `ucred` est une structure C d'entiers : la valeur nulle est valide.
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = libc::socklen_t::try_from(std::mem::size_of::<libc::ucred>())
            .map_err(|_| io::Error::other("taille de ucred"))?;
        // SAFETY: `fd` est ouvert pour la durée de l'emprunt ; `cred` et `len` décrivent un tampon
        // valide de la taille annoncée.
        let result = unsafe {
            libc::getsockopt(
                fd.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                std::ptr::from_mut(&mut cred).cast::<libc::c_void>(),
                &mut len,
            )
        };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        // Sous Linux, une socket sans pair rend pid 0 et uid -1 : pas d'identifiants.
        if cred.pid == 0 {
            return Err(io::Error::other("socket sans pair"));
        }
        Ok(cred.uid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut uid: libc::uid_t = 0;
        let mut gid: libc::gid_t = 0;
        // SAFETY: `fd` est ouvert pour la durée de l'emprunt ; `uid` et `gid` sont des sorties.
        if unsafe { libc::getpeereid(fd.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(uid)
    }
}

/// Décision : `Ok` seulement si l'entrée (`controls`) et la sortie (`images`) sont des sockets
/// dont le pair a l'uid `expected` ; sinon le motif du refus.
pub fn authorize(
    controls: io::Result<u32>,
    images: io::Result<u32>,
    expected: u32,
) -> Result<(), String> {
    for (name, peer) in [("entrée", controls), ("sortie", images)] {
        match peer {
            Ok(uid) if uid == expected => {}
            Ok(uid) => {
                return Err(format!(
                    "assistant de bureau lancé hors du démon de l'agent : {name} reliée à l'uid {uid}, pas au démon"
                ));
            }
            Err(error) => {
                return Err(format!(
                    "assistant de bureau lancé hors du démon de l'agent : {name} standard sans pair identifiable ({error})"
                ));
            }
        }
    }
    Ok(())
}

/// [`authorize`] sur les descripteurs `controls` et `images`.
pub fn check_daemon(
    controls: BorrowedFd<'_>,
    images: BorrowedFd<'_>,
    expected: u32,
) -> Result<(), String> {
    authorize(peer_uid(controls), peer_uid(images), expected)
}

#[cfg(test)]
mod tests {
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixStream;

    use super::*;

    fn me() -> u32 {
        // SAFETY: `getuid` n'échoue jamais.
        unsafe { libc::getuid() }
    }

    #[test]
    fn une_paire_de_sockets_rend_l_uid_de_son_createur() {
        let (ours, _theirs) = UnixStream::pair().expect("paire");
        assert_eq!(peer_uid(ours.as_fd()).expect("pair"), me());
    }

    #[test]
    fn un_tube_n_a_pas_de_pair() {
        let (reader, writer) = std::io::pipe().expect("tube");
        assert!(peer_uid(reader.as_fd()).is_err());
        assert!(peer_uid(writer.as_fd()).is_err());
    }

    #[test]
    fn la_decision_exige_les_deux_descripteurs_relies_a_l_uid_attendu() {
        assert_eq!(authorize(Ok(0), Ok(0), 0), Ok(()));
        let other = authorize(Ok(0), Ok(501), 0).expect_err("sortie d'un autre uid");
        assert!(other.contains("sortie") && other.contains("501"), "{other}");
        let other = authorize(Ok(501), Ok(0), 0).expect_err("entrée d'un autre uid");
        assert!(other.contains("entrée"), "{other}");
        let none = authorize(Err(io::Error::other("pas une socket")), Ok(0), 0)
            .expect_err("entrée sans pair");
        assert!(none.contains("pas une socket"), "{none}");
    }

    #[test]
    fn check_daemon_refuse_un_tube_et_un_autre_uid() {
        let (socket, _daemon) = UnixStream::pair().expect("paire");
        assert_eq!(check_daemon(socket.as_fd(), socket.as_fd(), me()), Ok(()));
        assert!(check_daemon(socket.as_fd(), socket.as_fd(), me().wrapping_add(1)).is_err());
        let (reader, writer) = std::io::pipe().expect("tube");
        assert!(check_daemon(reader.as_fd(), writer.as_fd(), me()).is_err());
        assert!(check_daemon(socket.as_fd(), writer.as_fd(), me()).is_err());
    }
}
