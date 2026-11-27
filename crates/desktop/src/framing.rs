//! Trames préfixées par leur longueur (u32 petit-boutiste) entre le service de l'agent et son
//! processus assistant de bureau : chacune est une trame encodée du relais (`RelayFrame`). Le
//! transport (tubes nommés sous Windows, tubes anonymes sous Linux) est propre au système.

use std::io::{self, Read, Write};

/// Taille maximale d'une trame (une trame du relais).
pub const MAX_PIPE_FRAME: usize = rmm_protocol::MAX_RELAY_FRAME_BYTES;

/// Écrit une trame.
pub fn write_frame(writer: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > MAX_PIPE_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "trame trop grande pour le tube",
        ));
    }
    let len = u32::try_from(bytes.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "trame trop grande"))?;
    let mut message = Vec::with_capacity(4 + bytes.len());
    message.extend_from_slice(&len.to_le_bytes());
    message.extend_from_slice(bytes);
    writer.write_all(&message)?;
    writer.flush()
}

/// Lit une trame ; `None` à la fin du flux entre deux trames. Une trame tronquée ou démesurée est
/// une erreur.
pub fn read_frame(reader: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    let mut read = 0;
    while read < len.len() {
        match reader.read(&mut len[read..])? {
            0 if read == 0 => return Ok(None),
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => read += n,
        }
    }
    let len = usize::try_from(u32::from_le_bytes(len))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "longueur illisible"))?;
    if len > MAX_PIPE_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "trame démesurée sur le tube",
        ));
    }
    let mut bytes = vec![0u8; len];
    reader.read_exact(&mut bytes)?;
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_trames_font_l_aller_retour_et_la_fin_est_reconnue() {
        let mut buffer = Vec::new();
        write_frame(&mut buffer, b"abc").expect("trame");
        write_frame(&mut buffer, b"").expect("trame vide");
        let mut reader = buffer.as_slice();
        assert_eq!(
            read_frame(&mut reader).expect("lecture"),
            Some(b"abc".to_vec())
        );
        assert_eq!(read_frame(&mut reader).expect("lecture"), Some(Vec::new()));
        assert_eq!(read_frame(&mut reader).expect("fin"), None);
    }

    #[test]
    fn une_trame_tronquee_ou_demesuree_est_une_erreur() {
        let mut buffer = Vec::new();
        write_frame(&mut buffer, b"abcdef").expect("trame");
        let mut truncated = &buffer[..buffer.len() - 1];
        assert!(read_frame(&mut truncated).is_err());
        let mut half_length = &buffer[..2];
        assert!(read_frame(&mut half_length).is_err());
        let huge = u32::try_from(MAX_PIPE_FRAME + 1)
            .expect("taille")
            .to_le_bytes();
        let mut oversized = huge.as_slice();
        assert!(read_frame(&mut oversized).is_err());
        assert!(write_frame(&mut Vec::new(), &vec![0; MAX_PIPE_FRAME + 1]).is_err());
    }
}
