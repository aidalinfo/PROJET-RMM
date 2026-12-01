//! Exécution de commandes, mode A (tâche ponctuelle, lot 2 ; CDC annexe C.6).
//!
//! [`OutputSink`] est portable : numérotation sans trou des `CommandOutput`, plafond de sortie,
//! décodage UTF-8 qui ne coupe pas un caractère entre deux morceaux. Le moteur de processus Unix
//! ([`unix`]) s'appuie dessus ; le moteur Windows (objets de travail, `agent-windows`) aussi.

// Pas sous Android : l'agent Android n'exécute pas de commandes (ADR 0020), et `setgroups`, `fchown`…
// n'y ont pas le sens d'un service root.
#[cfg(all(unix, not(target_os = "android")))]
pub mod unix;

use rmm_protocol::command::{
    CommandFinished, CommandOutput, CommandStatus, ExecContext, OutputStream,
};
use rmm_protocol::ids::JobId;
use rmm_protocol::messages::AgentMessage;
use time::OffsetDateTime;

use crate::dispatch::Outbox;

/// Sortie d'une exécution : découpe en `CommandOutput` numérotés de 0 sans trou, plafond de
/// `max_output_bytes` octets bruts (stdout + stderr) au-delà duquel la sortie est jetée et
/// `truncated` levé.
#[derive(Debug)]
pub struct OutputSink {
    outbox: Outbox,
    job_id: JobId,
    next_seq: u64,
    remaining: u64,
    truncated: bool,
    pending_stdout: Vec<u8>,
    pending_stderr: Vec<u8>,
}

impl OutputSink {
    pub fn new(outbox: Outbox, job_id: JobId, max_output_bytes: u64) -> Self {
        Self {
            outbox,
            job_id,
            next_seq: 0,
            remaining: max_output_bytes,
            truncated: false,
            pending_stdout: Vec::new(),
            pending_stderr: Vec::new(),
        }
    }

    pub fn job_id(&self) -> JobId {
        self.job_id
    }

    /// Vrai si une partie de la sortie a été jetée.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Nombre de morceaux émis.
    pub fn emitted(&self) -> u64 {
        self.next_seq
    }

    /// Ajoute des octets lus sur un flux. Au-delà du plafond, ils sont comptés comme jetés ; il faut
    /// continuer à lire les tubes pour ne pas bloquer le processus.
    pub fn push(&mut self, stream: OutputStream, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let available = usize::try_from(self.remaining).unwrap_or(usize::MAX);
        let kept = bytes.len().min(available);
        if kept < bytes.len() {
            self.truncated = true;
        }
        if kept == 0 {
            return;
        }
        self.remaining -= kept as u64;
        let exhausted = self.remaining == 0;
        let pending = self.pending_mut(stream);
        pending.extend_from_slice(&bytes[..kept]);
        let text = take_text(pending, exhausted);
        self.emit(stream, text);
    }

    /// Vide ce qui reste en attente (fin de flux) : une séquence UTF-8 incomplète devient U+FFFD.
    pub fn flush(&mut self) {
        for stream in [OutputStream::Stdout, OutputStream::Stderr] {
            let text = take_text(self.pending_mut(stream), true);
            self.emit(stream, text);
        }
    }

    /// Construit la fin d'exécution, après [`Self::flush`].
    pub fn finish(
        mut self,
        status: CommandStatus,
        context: ExecContext,
        started_at: OffsetDateTime,
        duration: std::time::Duration,
    ) -> CommandFinished {
        self.flush();
        CommandFinished {
            job_id: self.job_id,
            status,
            context,
            started_at,
            duration_ms: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
            output_truncated: self.truncated,
        }
    }

    fn pending_mut(&mut self, stream: OutputStream) -> &mut Vec<u8> {
        match stream {
            OutputStream::Stdout => &mut self.pending_stdout,
            OutputStream::Stderr => &mut self.pending_stderr,
        }
    }

    fn emit(&mut self, stream: OutputStream, data: String) {
        if data.is_empty() {
            return;
        }
        let message = AgentMessage::CommandOutput(CommandOutput {
            job_id: self.job_id,
            seq: self.next_seq,
            stream,
            data,
        });
        self.next_seq += 1;
        if let Err(error) = self.outbox.send(message) {
            tracing::debug!(%error, job_id = %self.job_id, "sortie de commande non transmise");
        }
    }
}

/// Extrait le texte décodable de `buffer`, en gardant de côté une séquence UTF-8 incomplète en fin
/// de tampon (sauf si `flush`).
fn take_text(buffer: &mut Vec<u8>, flush: bool) -> String {
    let keep = if flush {
        0
    } else {
        incomplete_utf8_suffix(buffer)
    };
    let cut = buffer.len() - keep;
    let text = String::from_utf8_lossy(&buffer[..cut]).into_owned();
    buffer.drain(..cut);
    text
}

/// Longueur d'une séquence UTF-8 commencée mais incomplète à la fin de `bytes` (0 à 3).
fn incomplete_utf8_suffix(bytes: &[u8]) -> usize {
    for back in 1..=bytes.len().min(3) {
        let byte = bytes[bytes.len() - back];
        if byte & 0xC0 == 0x80 {
            // Octet de continuation : on remonte vers le début de la séquence.
            continue;
        }
        let needed = match byte {
            0xF0..=0xF7 => 4,
            0xE0..=0xEF => 3,
            0xC0..=0xDF => 2,
            _ => return 0,
        };
        return if needed > back { back } else { 0 };
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    fn sink(max: u64) -> (OutputSink, mpsc::UnboundedReceiver<AgentMessage>) {
        let (outbox, rx) = Outbox::channel();
        (OutputSink::new(outbox, JobId::new_random(), max), rx)
    }

    fn drain(rx: &mut mpsc::UnboundedReceiver<AgentMessage>) -> Vec<CommandOutput> {
        let mut out = Vec::new();
        while let Ok(message) = rx.try_recv() {
            match message {
                AgentMessage::CommandOutput(output) => out.push(output),
                other => panic!("message inattendu : {other:?}"),
            }
        }
        out
    }

    #[test]
    fn les_morceaux_sont_numerotes_sans_trou_sur_les_deux_flux() {
        let (mut sink, mut rx) = sink(1024);
        sink.push(OutputStream::Stdout, b"a");
        sink.push(OutputStream::Stderr, b"b");
        sink.push(OutputStream::Stdout, b"c");
        let outputs = drain(&mut rx);
        let seqs: Vec<u64> = outputs.iter().map(|o| o.seq).collect();
        assert_eq!(seqs, vec![0, 1, 2]);
        assert_eq!(outputs[1].stream, OutputStream::Stderr);
        assert!(!sink.truncated());
    }

    #[test]
    fn un_caractere_coupe_entre_deux_lectures_reste_entier() {
        let (mut sink, mut rx) = sink(1024);
        let text = "é€😀".as_bytes();
        for byte in text {
            sink.push(OutputStream::Stdout, std::slice::from_ref(byte));
        }
        let joined: String = drain(&mut rx).into_iter().map(|o| o.data).collect();
        assert_eq!(joined, "é€😀");
    }

    #[test]
    fn la_sortie_au_dela_du_plafond_est_jetee_et_signalee() {
        let (mut sink, mut rx) = sink(5);
        sink.push(OutputStream::Stdout, b"abc");
        sink.push(OutputStream::Stderr, b"defgh");
        sink.push(OutputStream::Stdout, b"ijk");
        let finished = sink.finish(
            CommandStatus::Completed { exit_code: 0 },
            ExecContext::System,
            OffsetDateTime::now_utc(),
            std::time::Duration::from_millis(3),
        );
        let total: usize = drain(&mut rx).iter().map(|o| o.data.len()).sum();
        assert_eq!(total, 5);
        assert!(finished.output_truncated);
        assert_eq!(finished.duration_ms, 3);
    }

    #[test]
    fn un_octet_invalide_est_remplace_a_la_fin() {
        let (mut sink, mut rx) = sink(64);
        sink.push(OutputStream::Stdout, &[b'x', 0xE2, 0x82]);
        sink.flush();
        let joined: String = drain(&mut rx).into_iter().map(|o| o.data).collect();
        assert_eq!(joined, "x\u{FFFD}");
    }

    #[test]
    fn le_suffixe_incomplet_est_detecte() {
        assert_eq!(incomplete_utf8_suffix(b"abc"), 0);
        assert_eq!(incomplete_utf8_suffix(&[b'a', 0xC3]), 1);
        assert_eq!(incomplete_utf8_suffix(&[0xE2, 0x82]), 2);
        assert_eq!(incomplete_utf8_suffix(&[0xF0, 0x9F, 0x98]), 3);
        assert_eq!(incomplete_utf8_suffix("é".as_bytes()), 0);
        assert_eq!(incomplete_utf8_suffix("😀".as_bytes()), 0);
    }
}
