//! En-tête du protocole PROXY, version 2 (binaire), envoyé par un proxy de confiance placé devant
//! l'écouteur agents en passage TCP (Caddy layer4, Traefik) : il porte l'adresse de l'agent, que la
//! connexion TCP ne montre plus (#33, ADR 0030).
//!
//! Analyseur écrit pour ce projet d'après la spécification publiée par HAProxy
//! (`doc/proxy-protocol.txt`, section 2.2), sans code repris d'ailleurs (CDC §4.2). Il ne lit que ce
//! dont la passerelle a besoin :
//!
//! - 16 octets fixes : signature de 12 octets, version et commande, famille et transport, longueur
//!   du bloc d'adresses (gros-boutiste) ;
//! - le bloc d'adresses, de cette longueur exacte : adresse **source** pour `TCP4` et `TCP6`. Les
//!   adresses de destination, les ports et les TLV qui suivent sont lus puis ignorés.
//!
//! La commande `LOCAL` (connexion ouverte par le proxy lui-même, une sonde par exemple) et les
//! familles `UNSPEC` et `UNIX` ne portent pas d'adresse IP utile : la connexion vaut alors pour
//! elle-même ([`Source::Connection`]). Tout le reste est refusé : version autre que 2, commande
//! inconnue, transport datagramme, famille inconnue, bloc trop court pour sa famille ou plus long que
//! [`MAX_ADDRESS_BLOCK`].
//!
//! La lecture ne consomme **que** l'en-tête (16 octets, puis exactement la longueur annoncée) : les
//! octets suivants, le TLS de l'agent, restent dans la socket.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use tokio::io::{AsyncRead, AsyncReadExt};

/// Signature qui ouvre tout en-tête PROXY v2.
pub(crate) const SIGNATURE: [u8; 12] = *b"\r\n\r\n\0\r\nQUIT\n";
/// Partie fixe de l'en-tête : signature, version et commande, famille, longueur.
pub(crate) const FIXED_LEN: usize = 16;
/// Bloc d'adresses le plus long accepté. `TCP6` en demande 36, `UNIX` 216 ; le reste ne peut être que
/// des TLV, que la passerelle ignore. Au-delà, l'en-tête est refusé plutôt que lu.
pub(crate) const MAX_ADDRESS_BLOCK: usize = 512;

const VERSION_2: u8 = 0x2;
const COMMAND_LOCAL: u8 = 0x0;
const COMMAND_PROXY: u8 = 0x1;
const FAMILY_UNSPEC: u8 = 0x0;
const FAMILY_INET: u8 = 0x1;
const FAMILY_INET6: u8 = 0x2;
const FAMILY_UNIX: u8 = 0x3;
const TRANSPORT_UNSPEC: u8 = 0x0;
const TRANSPORT_STREAM: u8 = 0x1;
/// Bloc d'adresses `TCP4` : source, destination (4 octets chacune), deux ports.
const INET_BLOCK: usize = 12;
/// Bloc d'adresses `TCP6` : source, destination (16 octets chacune), deux ports.
const INET6_BLOCK: usize = 36;

/// Adresse source retenue d'après l'en-tête.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// `LOCAL`, ou famille sans adresse IP (`UNSPEC`, `UNIX`) : l'adresse du pair TCP vaut.
    Connection,
    /// Adresse source de la connexion d'origine (`TCP4`, `TCP6`).
    Address(IpAddr),
}

/// En-tête absent, illisible ou non pris en charge.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ProxyHeaderError {
    #[error("signature PROXY v2 absente")]
    Signature,
    #[error("version {0} du protocole PROXY non prise en charge (2 attendue)")]
    Version(u8),
    #[error("commande PROXY inconnue : {0:#x}")]
    Command(u8),
    #[error("famille ou transport PROXY non pris en charge : {0:#04x}")]
    Family(u8),
    #[error("bloc d'adresses PROXY de {0} octets : au plus {MAX_ADDRESS_BLOCK}")]
    TooLong(usize),
    #[error("en-tête PROXY tronqué")]
    Truncated,
    #[error("lecture de l'en-tête PROXY : {0}")]
    Io(#[from] io::Error),
}

/// Partie fixe analysée : ce qu'il reste à lire, et comment l'interpréter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fixed {
    command: u8,
    family: u8,
    transport: u8,
    block_len: usize,
}

fn parse_fixed(fixed: &[u8; FIXED_LEN]) -> Result<Fixed, ProxyHeaderError> {
    if fixed[..SIGNATURE.len()] != SIGNATURE {
        return Err(ProxyHeaderError::Signature);
    }
    let version = fixed[12] >> 4;
    if version != VERSION_2 {
        return Err(ProxyHeaderError::Version(version));
    }
    let command = fixed[12] & 0x0f;
    if command != COMMAND_LOCAL && command != COMMAND_PROXY {
        return Err(ProxyHeaderError::Command(command));
    }
    let block_len = usize::from(u16::from_be_bytes([fixed[14], fixed[15]]));
    if block_len > MAX_ADDRESS_BLOCK {
        return Err(ProxyHeaderError::TooLong(block_len));
    }
    Ok(Fixed {
        command,
        family: fixed[13] >> 4,
        transport: fixed[13] & 0x0f,
        block_len,
    })
}

fn parse_block(fixed: Fixed, block: &[u8]) -> Result<Source, ProxyHeaderError> {
    if fixed.command == COMMAND_LOCAL {
        // La spécification demande d'ignorer le bloc d'adresses d'une connexion `LOCAL`.
        return Ok(Source::Connection);
    }
    let family_byte = (fixed.family << 4) | fixed.transport;
    match (fixed.family, fixed.transport) {
        (FAMILY_UNSPEC, _) | (FAMILY_UNIX, TRANSPORT_UNSPEC | TRANSPORT_STREAM) => {
            Ok(Source::Connection)
        }
        (FAMILY_INET, TRANSPORT_STREAM) => {
            let source: [u8; 4] = source_bytes(block, INET_BLOCK)?;
            Ok(Source::Address(IpAddr::V4(Ipv4Addr::from(source))))
        }
        (FAMILY_INET6, TRANSPORT_STREAM) => {
            let source: [u8; 16] = source_bytes(block, INET6_BLOCK)?;
            // Une adresse IPv4 transportée en IPv6 (`::ffff:a.b.c.d`) redevient IPv4.
            Ok(Source::Address(
                IpAddr::V6(Ipv6Addr::from(source)).to_canonical(),
            ))
        }
        _ => Err(ProxyHeaderError::Family(family_byte)),
    }
}

/// Adresse source (`N` premiers octets) d'un bloc qui doit faire au moins `min_len` octets.
fn source_bytes<const N: usize>(block: &[u8], min_len: usize) -> Result<[u8; N], ProxyHeaderError> {
    if block.len() < min_len {
        return Err(ProxyHeaderError::Truncated);
    }
    block
        .get(..N)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(ProxyHeaderError::Truncated)
}

/// Analyse un en-tête complet en tête de `bytes` ; rend la source et le nombre d'octets de l'en-tête.
#[cfg(test)]
fn parse(bytes: &[u8]) -> Result<(Source, usize), ProxyHeaderError> {
    let fixed: &[u8; FIXED_LEN] = bytes
        .get(..FIXED_LEN)
        .and_then(|head| head.try_into().ok())
        .ok_or(ProxyHeaderError::Truncated)?;
    let fixed = parse_fixed(fixed)?;
    let end = FIXED_LEN + fixed.block_len;
    let block = bytes
        .get(FIXED_LEN..end)
        .ok_or(ProxyHeaderError::Truncated)?;
    Ok((parse_block(fixed, block)?, end))
}

/// Lit l'en-tête en tête du flux, et lui seul. Le délai est à la charge de l'appelant.
pub(crate) async fn read_header<S: AsyncRead + Unpin>(
    stream: &mut S,
) -> Result<Source, ProxyHeaderError> {
    let mut fixed = [0u8; FIXED_LEN];
    stream.read_exact(&mut fixed).await.map_err(eof_truncated)?;
    let fixed = parse_fixed(&fixed)?;
    let mut block = [0u8; MAX_ADDRESS_BLOCK];
    let block = &mut block[..fixed.block_len];
    stream.read_exact(block).await.map_err(eof_truncated)?;
    parse_block(fixed, block)
}

fn eof_truncated(error: io::Error) -> ProxyHeaderError {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        ProxyHeaderError::Truncated
    } else {
        ProxyHeaderError::Io(error)
    }
}

#[cfg(test)]
#[path = "../../protocol/tests/fuzz/mod.rs"]
mod fuzz;

#[cfg(test)]
mod tests {
    use super::*;

    /// En-tête PROXY v2 : octet de version et commande, octet de famille, bloc d'adresses.
    fn header(version_command: u8, family: u8, block: &[u8]) -> Vec<u8> {
        let mut bytes = SIGNATURE.to_vec();
        bytes.push(version_command);
        bytes.push(family);
        let len = u16::try_from(block.len()).expect("longueur");
        bytes.extend_from_slice(&len.to_be_bytes());
        bytes.extend_from_slice(block);
        bytes
    }

    fn tcp4_block(source: [u8; 4]) -> Vec<u8> {
        let mut block = source.to_vec();
        block.extend_from_slice(&[172, 30, 0, 30]);
        block.extend_from_slice(&51_000u16.to_be_bytes());
        block.extend_from_slice(&8443u16.to_be_bytes());
        block
    }

    fn tcp6_block(source: Ipv6Addr) -> Vec<u8> {
        let mut block = source.octets().to_vec();
        block.extend_from_slice(&Ipv6Addr::LOCALHOST.octets());
        block.extend_from_slice(&51_000u16.to_be_bytes());
        block.extend_from_slice(&8443u16.to_be_bytes());
        block
    }

    #[test]
    fn tcp4_rend_l_adresse_source() {
        let bytes = header(0x21, 0x11, &tcp4_block([203, 0, 113, 7]));
        let (source, len) = parse(&bytes).expect("en-tête TCP4");
        assert_eq!(source, Source::Address(IpAddr::from([203, 0, 113, 7])));
        assert_eq!(len, FIXED_LEN + INET_BLOCK);
    }

    #[test]
    fn tcp6_rend_l_adresse_source_et_ramene_l_ipv4_transportee() {
        let v6: Ipv6Addr = "2001:db8::42".parse().expect("adresse");
        let (source, len) = parse(&header(0x21, 0x21, &tcp6_block(v6))).expect("en-tête TCP6");
        assert_eq!(source, Source::Address(IpAddr::V6(v6)));
        assert_eq!(len, FIXED_LEN + INET6_BLOCK);

        let mapped = Ipv4Addr::new(198, 51, 100, 9).to_ipv6_mapped();
        let (source, _) = parse(&header(0x21, 0x21, &tcp6_block(mapped))).expect("TCP6");
        assert_eq!(source, Source::Address(IpAddr::from([198, 51, 100, 9])));
    }

    #[test]
    fn les_tlv_apres_les_adresses_sont_ignores() {
        let mut block = tcp4_block([192, 0, 2, 1]);
        // TLV PP2_TYPE_AUTHORITY (0x02), 3 octets.
        block.extend_from_slice(&[0x02, 0x00, 0x03, b'a', b'b', b'c']);
        let (source, len) = parse(&header(0x21, 0x11, &block)).expect("en-tête avec TLV");
        assert_eq!(source, Source::Address(IpAddr::from([192, 0, 2, 1])));
        assert_eq!(len, FIXED_LEN + block.len());
    }

    #[test]
    fn local_et_familles_sans_ip_gardent_la_connexion() {
        // LOCAL : le bloc est ignoré, quel qu'il soit.
        assert_eq!(
            parse(&header(0x20, 0x00, &[])).expect("LOCAL").0,
            Source::Connection
        );
        assert_eq!(
            parse(&header(0x20, 0x11, &[1, 2]))
                .expect("LOCAL avec bloc")
                .0,
            Source::Connection
        );
        assert_eq!(
            parse(&header(0x21, 0x00, &[])).expect("UNSPEC").0,
            Source::Connection
        );
        assert_eq!(
            parse(&header(0x21, 0x31, &[0; 216])).expect("UNIX").0,
            Source::Connection
        );
    }

    #[test]
    fn signature_fausse_refusee() {
        let mut bytes = header(0x21, 0x11, &tcp4_block([203, 0, 113, 7]));
        bytes[0] = b'P';
        assert!(matches!(parse(&bytes), Err(ProxyHeaderError::Signature)));
        // Un client TLS direct : ClientHello, pas un en-tête PROXY.
        let mut client_hello = vec![0x16, 0x03, 0x01, 0x02, 0x00, 0x01];
        client_hello.resize(64, 0);
        assert!(matches!(
            parse(&client_hello),
            Err(ProxyHeaderError::Signature)
        ));
        // Version 1 en texte.
        assert!(matches!(
            parse(b"PROXY TCP4 203.0.113.7 10.0.0.1 1 2\r\n"),
            Err(ProxyHeaderError::Signature)
        ));
    }

    #[test]
    fn version_commande_et_famille_inconnues_refusees() {
        let block = tcp4_block([203, 0, 113, 7]);
        assert!(matches!(
            parse(&header(0x11, 0x11, &block)),
            Err(ProxyHeaderError::Version(1))
        ));
        assert!(matches!(
            parse(&header(0x22, 0x11, &block)),
            Err(ProxyHeaderError::Command(2))
        ));
        // UDP4 : la passerelle ne reçoit que du TCP.
        assert!(matches!(
            parse(&header(0x21, 0x12, &block)),
            Err(ProxyHeaderError::Family(0x12))
        ));
        assert!(matches!(
            parse(&header(0x21, 0x41, &block)),
            Err(ProxyHeaderError::Family(0x41))
        ));
    }

    #[test]
    fn en_tete_tronque_ou_trop_long_refuse() {
        let bytes = header(0x21, 0x11, &tcp4_block([203, 0, 113, 7]));
        // Partie fixe incomplète, puis bloc plus court que la longueur annoncée.
        assert!(matches!(
            parse(&bytes[..10]),
            Err(ProxyHeaderError::Truncated)
        ));
        assert!(matches!(
            parse(&bytes[..bytes.len() - 1]),
            Err(ProxyHeaderError::Truncated)
        ));
        // Longueur annoncée trop courte pour la famille.
        assert!(matches!(
            parse(&header(0x21, 0x11, &[203, 0, 113])),
            Err(ProxyHeaderError::Truncated)
        ));
        assert!(matches!(
            parse(&header(0x21, 0x21, &[0; 20])),
            Err(ProxyHeaderError::Truncated)
        ));
        // Longueur au-delà du plafond : refusée sans lire le bloc.
        let mut too_long = header(0x21, 0x11, &[]);
        too_long[14..16].copy_from_slice(&u16::MAX.to_be_bytes());
        assert!(matches!(
            parse(&too_long),
            Err(ProxyHeaderError::TooLong(65_535))
        ));
        let at_limit = header(0x21, 0x11, &[0; MAX_ADDRESS_BLOCK]);
        assert!(parse(&at_limit).is_ok());
        let over = header(0x21, 0x11, &[0; MAX_ADDRESS_BLOCK + 1]);
        assert!(matches!(parse(&over), Err(ProxyHeaderError::TooLong(513))));
    }

    #[tokio::test]
    async fn la_lecture_ne_consomme_que_l_en_tete() {
        let mut bytes = header(0x21, 0x11, &tcp4_block([203, 0, 113, 7]));
        bytes.extend_from_slice(b"\x16\x03\x01suite TLS");
        let mut stream = bytes.as_slice();
        let source = read_header(&mut stream).await.expect("en-tête");
        assert_eq!(source, Source::Address(IpAddr::from([203, 0, 113, 7])));
        assert_eq!(stream, b"\x16\x03\x01suite TLS");
    }

    #[tokio::test]
    async fn la_lecture_d_un_flux_trop_court_echoue() {
        let bytes = header(0x21, 0x21, &tcp6_block(Ipv6Addr::LOCALHOST));
        let mut stream = &bytes[..bytes.len() - 4];
        assert!(matches!(
            read_header(&mut stream).await,
            Err(ProxyHeaderError::Truncated)
        ));
        let mut empty: &[u8] = &[];
        assert!(matches!(
            read_header(&mut empty).await,
            Err(ProxyHeaderError::Truncated)
        ));
    }

    /// #73 : aucun en-tête altéré ne fait paniquer l'analyseur ni lire au-delà de sa borne, et la
    /// lecture depuis la socket conclut comme l'analyse d'un bloc.
    #[test]
    fn l_en_tete_supporte_les_mutations() {
        let mut followed = header(0x21, 0x11, &tcp4_block([192, 0, 2, 1]));
        followed.extend_from_slice(b"suite TLS");
        let mut too_long = header(0x21, 0x11, &[]);
        too_long[14..16].copy_from_slice(&u16::MAX.to_be_bytes());
        let corpus = vec![
            Vec::new(),
            SIGNATURE.to_vec(),
            followed,
            header(0x21, 0x21, &tcp6_block(Ipv6Addr::LOCALHOST)),
            header(0x20, 0x00, &[]),
            header(0x21, 0x31, &[0; 216]),
            header(0x21, 0x11, &[1; 3]),
            header(0x21, 0x11, &[1; MAX_ADDRESS_BLOCK]),
            too_long,
        ];
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        let summary = fuzz::run("en-tête PROXY v2", 20_000, &corpus, |input| {
            let mut stream = input;
            let read = runtime.block_on(read_header(&mut stream));
            let consumed = input.len() - stream.len();
            assert!(consumed <= FIXED_LEN + MAX_ADDRESS_BLOCK);
            match (parse(input), read) {
                (Ok((source, len)), Ok(read)) => {
                    assert_eq!(source, read);
                    assert_eq!(consumed, len, "la suite reste dans la socket");
                    true
                }
                (Err(_), Err(_)) => false,
                (parsed, read) => panic!("{parsed:?} et {read:?}"),
            }
        });
        assert!(summary.accepted > 0 && summary.accepted < summary.executions);
    }
}
