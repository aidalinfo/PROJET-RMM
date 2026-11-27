//! Lecture de l'en-tête de la requête HTTP d'une connexion de l'écouteur agents, pour l'aiguiller
//! selon son chemin (WebSocket `/agent` et `/relay`, ou HTTP simple pour les téléchargements), puis
//! flux qui rend d'abord les octets déjà lus : celui qui sert la connexion la relit en entier.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf};

/// Taille maximale de l'en-tête d'une requête (ligne de requête et champs).
pub(crate) const MAX_REQUEST_HEAD: usize = 8 * 1024;

/// Lit jusqu'à la fin de l'en-tête HTTP (`\r\n\r\n`) et rend tout ce qui a été lu (l'en-tête, et
/// peut-être le début de ce qui suit).
pub(crate) async fn read_request_head<S>(stream: &mut S) -> io::Result<Vec<u8>>
where
    S: AsyncRead + Unpin,
{
    let mut head = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        // On ne cherche la fin que dans la partie neuve (et les 3 octets d'avant).
        let from = head.len().saturating_sub(3);
        head.extend_from_slice(&chunk[..read]);
        if head[from..].windows(4).any(|w| w == b"\r\n\r\n") {
            return Ok(head);
        }
        if head.len() > MAX_REQUEST_HEAD {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "en-tête de requête trop long",
            ));
        }
    }
}

/// Chemin de la ligne de requête (`GET /agent HTTP/1.1`), sans la requête (`?…`) ni le fragment.
pub(crate) fn request_path(head: &[u8]) -> Option<&str> {
    let line_end = head.windows(2).position(|w| w == b"\r\n")?;
    let line = std::str::from_utf8(&head[..line_end]).ok()?;
    let mut parts = line.split(' ');
    let _method = parts.next()?;
    let target = parts.next()?;
    let _version = parts.next()?;
    target.split(['?', '#']).next()
}

/// Flux qui rend d'abord `prefix`, puis lit `inner` ; l'écriture va directement à `inner`.
pub(crate) struct Rewind<S> {
    prefix: Vec<u8>,
    consumed: usize,
    inner: S,
}

impl<S> Rewind<S> {
    pub(crate) fn new(prefix: Vec<u8>, inner: S) -> Self {
        Self {
            prefix,
            consumed: 0,
            inner,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Rewind<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let remaining = &this.prefix[this.consumed..];
        if !remaining.is_empty() {
            let count = remaining.len().min(buf.remaining());
            buf.put_slice(&remaining[..count]);
            this.consumed += count;
            if this.consumed == this.prefix.len() {
                this.prefix = Vec::new();
                this.consumed = 0;
            }
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Rewind<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt;

    use super::*;

    #[test]
    fn le_chemin_se_lit_sans_la_requete() {
        assert_eq!(
            request_path(b"GET /agent HTTP/1.1\r\nHost: x\r\n\r\n"),
            Some("/agent")
        );
        assert_eq!(
            request_path(b"GET /packages/a/b/c?x=1 HTTP/1.1\r\n\r\n"),
            Some("/packages/a/b/c")
        );
        assert_eq!(request_path(b"GET /agent\r\n\r\n"), None);
        assert_eq!(request_path(b"GET /agent HTTP/1.1"), None);
        assert_eq!(request_path(b"\xff\xfe /x HTTP/1.1\r\n\r\n"), None);
    }

    #[tokio::test]
    async fn l_en_tete_est_relu_puis_le_reste_du_flux() {
        let (mut client, server) = tokio::io::duplex(64);
        client
            .write_all(b"GET /relay HTTP/1.1\r\nHost: x\r\n\r\nsuite")
            .await
            .expect("écriture");
        drop(client);
        let mut server = server;
        let head = read_request_head(&mut server).await.expect("en-tête");
        assert_eq!(request_path(&head), Some("/relay"));
        let mut replay = Rewind::new(head, server);
        let mut all = String::new();
        replay.read_to_string(&mut all).await.expect("lecture");
        assert_eq!(all, "GET /relay HTTP/1.1\r\nHost: x\r\n\r\nsuite");
    }

    #[tokio::test]
    async fn un_en_tete_demesure_ou_coupe_est_refuse() {
        let (mut client, mut server) = tokio::io::duplex(64 * 1024);
        let long = format!("GET /{} HTTP/1.1\r\n", "a".repeat(MAX_REQUEST_HEAD));
        client.write_all(long.as_bytes()).await.expect("écriture");
        let refused = read_request_head(&mut server).await;
        assert_eq!(
            refused.map_err(|e| e.kind()).err(),
            Some(io::ErrorKind::InvalidData)
        );

        let (mut client, mut server) = tokio::io::duplex(64);
        client.write_all(b"GET /agent HTT").await.expect("écriture");
        drop(client);
        let cut = read_request_head(&mut server).await;
        assert_eq!(
            cut.map_err(|e| e.kind()).err(),
            Some(io::ErrorKind::UnexpectedEof)
        );
    }
}
