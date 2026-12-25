//! Cadres du tube entre le service et l'assistant de bureau sous mutations (#73). L'assistant tourne
//! dans la session de l'utilisateur : le service ne fait pas confiance à ce qu'il écrit.

#![allow(clippy::expect_used)]

#[path = "../../protocol/tests/fuzz/mod.rs"]
mod fuzz;

use rmm_desktop::framing::{MAX_PIPE_FRAME, read_frame, write_frame};

#[test]
fn le_tube_supporte_les_mutations() {
    let mut two = Vec::new();
    write_frame(&mut two, b"\x01{\"type\":\"release_all\"}").expect("trame");
    write_frame(&mut two, b"").expect("trame vide");
    let too_long = u32::try_from(MAX_PIPE_FRAME + 1).expect("u32");
    let corpus = vec![
        Vec::new(),
        vec![1, 0],
        vec![5, 0, 0, 0, 1],
        two,
        too_long.to_le_bytes().to_vec(),
        u32::MAX.to_le_bytes().to_vec(),
    ];
    let summary = fuzz::run("cadres du tube", 10_000, &corpus, |input| {
        let mut reader = input;
        let mut read = Vec::new();
        // Chaque trame lue consomme au moins ses quatre octets de longueur : la boucle se termine.
        let clean_end = loop {
            match read_frame(&mut reader) {
                Ok(Some(frame)) => {
                    assert!(frame.len() <= MAX_PIPE_FRAME);
                    write_frame(&mut read, &frame).expect("réécriture");
                }
                Ok(None) => break true,
                Err(_) => break false,
            }
        };
        // Les trames rendues sont exactement le début du flux ; tout le flux s'il finit proprement.
        assert!(input.starts_with(&read));
        assert!(!clean_end || read.len() == input.len());
        clean_end
    });
    assert!(summary.accepted > 0 && summary.accepted < summary.executions);
}
