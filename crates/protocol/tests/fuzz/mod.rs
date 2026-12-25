//! Harnais de fuzzing du dépôt (#73) : mutations pseudo-aléatoires **déterministes** d'un corpus,
//! sans réseau, sans dépendance et sur la chaîne Rust stable épinglée (cargo-fuzz et libFuzzer
//! demandent une chaîne nightly et un compilateur C++). Il n'est pas guidé par la couverture : c'est
//! le corpus, valide et malformé, qui l'amène au fond des analyseurs.
//!
//! Partagé par inclusion (`#[path]`) entre les crates dont les analyseurs sont internes. Réglages :
//!
//! - `RMM_FUZZ_SEED` : graine (défaut fixe : la passe de CI rejoue toujours les mêmes entrées) ;
//! - `RMM_FUZZ_SECONDS` : durée **par cible**, au lieu du nombre d'exécutions par défaut (campagne
//!   longue, `.seve/workflows/fuzz.yml`).
//!
//! Une panique affiche la cible, la graine et l'entrée en hexadécimal. Le cas d'une faiblesse non
//! corrigée ne rejoint pas le corpus publié : voir SECURITY.md.

// Chaque crate qui inclut ce module n'en utilise qu'une partie.
#![allow(dead_code)]

use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::{Duration, Instant};

/// Graine de la passe de CI.
const DEFAULT_SEED: u64 = 0x0000_0073_2026_1224;
/// Taille maximale d'une entrée mutée. Les bornes de plusieurs mébioctets ont leurs propres essais.
const MAX_INPUT: usize = 16 * 1024;
/// Exécutions entre deux lectures de l'horloge.
const CLOCK_EVERY: u64 = 64;

/// Entiers qui tombent sur des bornes de longueur, de signe ou de type.
const EDGE_INTEGERS: [u32; 12] = [
    0,
    1,
    0x7f,
    0x80,
    0xff,
    0x100,
    0x7fff,
    0x8000,
    0xffff,
    0x0080_0001,
    0x7fff_ffff,
    0xffff_ffff,
];

/// Fragments insérés tels quels : syntaxe JSON, nombres hors type, échappements, chemins, UTF-8
/// valide de plusieurs octets et invalide.
const TOKENS: [&[u8]; 28] = [
    b"{",
    b"}",
    b"[",
    b"]",
    b"\"",
    b",",
    b":",
    b"null",
    b"true",
    b"-1",
    b"1e999",
    b"0.5",
    b"18446744073709551616",
    b"\\u0000",
    b"\\ud800",
    b"\"type\":",
    b"\"v\":2,",
    b"[[[[[[[[[[[[[[[[",
    b"\\\\",
    b"\\",
    b"..",
    b"/",
    b"UNC\\",
    b"\0",
    b"\r\n",
    "é".as_bytes(),
    "😀".as_bytes(),
    b"\xff\xfe",
];

/// Générateur splitmix64 : petit, reproductible, sans usage cryptographique.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Entier de `0..bound` (`0` si `bound` est nul).
    pub fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next() % bound as u64) as usize
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }
}

/// Bilan d'une cible : le nombre d'entrées acceptées prouve que les mutations dépassent les
/// premiers contrôles.
#[derive(Debug, Clone, Copy)]
pub struct Summary {
    pub executions: u64,
    pub accepted: u64,
}

/// Joue une cible : le corpus tel quel, puis ses mutations. `target` rend `true` si l'entrée est
/// acceptée par l'analyseur, et panique si une propriété est violée.
pub fn run(
    name: &str,
    executions: u64,
    corpus: &[Vec<u8>],
    mut target: impl FnMut(&[u8]) -> bool,
) -> Summary {
    assert!(!corpus.is_empty(), "corpus vide");
    let seed = setting("RMM_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let duration = setting("RMM_FUZZ_SECONDS").map(Duration::from_secs);
    let started = Instant::now();
    let mut rng = Rng::new(seed ^ name_hash(name));
    let mut summary = Summary {
        executions: 0,
        accepted: 0,
    };
    for input in corpus {
        execute(name, seed, input, &mut target, &mut summary);
    }
    let mut round = 0u64;
    loop {
        let finished = match duration {
            Some(limit) => round.is_multiple_of(CLOCK_EVERY) && started.elapsed() >= limit,
            None => round >= executions,
        };
        if finished {
            break;
        }
        round += 1;
        let input = mutate(&mut rng, corpus);
        execute(name, seed, &input, &mut target, &mut summary);
    }
    println!(
        "fuzz {name} : graine {seed:#x}, {} exécutions, {} acceptées, {:.1} s",
        summary.executions,
        summary.accepted,
        started.elapsed().as_secs_f64()
    );
    summary
}

fn execute(
    name: &str,
    seed: u64,
    input: &[u8],
    target: &mut impl FnMut(&[u8]) -> bool,
    summary: &mut Summary,
) {
    summary.executions += 1;
    match catch_unwind(AssertUnwindSafe(|| target(input))) {
        Ok(true) => summary.accepted += 1,
        Ok(false) => {}
        Err(panic) => {
            let mut hex = String::with_capacity(input.len() * 2);
            for byte in input {
                // Écrire dans une `String` n'échoue pas.
                write!(hex, "{byte:02x}").expect("hexadécimal");
            }
            eprintln!(
                "fuzz {name} : panique, graine {seed:#x}, exécution {}, entrée {hex}",
                summary.executions
            );
            resume_unwind(panic);
        }
    }
}

fn setting(name: &str) -> Option<u64> {
    let value = std::env::var(name).ok()?;
    Some(
        value
            .parse()
            .unwrap_or_else(|error| panic!("{name}={value} : entier attendu ({error})")),
    )
}

/// FNV-1a : chaque cible a sa propre suite de mutations pour une même graine.
fn name_hash(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Une entrée du corpus, altérée une à six fois.
fn mutate(rng: &mut Rng, corpus: &[Vec<u8>]) -> Vec<u8> {
    let mut input = corpus[rng.below(corpus.len())].clone();
    for _ in 0..=rng.below(6) {
        mutate_once(rng, corpus, &mut input);
    }
    input.truncate(MAX_INPUT);
    input
}

fn mutate_once(rng: &mut Rng, corpus: &[Vec<u8>], input: &mut Vec<u8>) {
    let at = rng.below(input.len() + 1);
    let end = (at + 1 + rng.below(32)).min(input.len());
    match rng.below(9) {
        0 => {
            if let Some(byte) = input.get_mut(at) {
                *byte ^= 1 << rng.below(8);
            }
        }
        1 => {
            if let Some(byte) = input.get_mut(at) {
                *byte = rng.byte();
            }
        }
        2 => input.truncate(at),
        3 => {
            input.drain(at..end);
        }
        4 => {
            let copy = input[at..end].to_vec();
            input.splice(at..at, copy);
        }
        5 => {
            let token = TOKENS[rng.below(TOKENS.len())];
            input.splice(at..at, token.iter().copied());
        }
        6 => {
            let token = TOKENS[rng.below(TOKENS.len())];
            input.splice(at..end, token.iter().copied());
        }
        7 => {
            let value = EDGE_INTEGERS[rng.below(EDGE_INTEGERS.len())];
            let bytes = if rng.below(2) == 0 {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            };
            let width = [1, 2, 4][rng.below(3)];
            for (offset, byte) in bytes.iter().take(width).enumerate() {
                if let Some(slot) = input.get_mut(at + offset) {
                    *slot = *byte;
                }
            }
        }
        _ => {
            let other = &corpus[rng.below(corpus.len())];
            let from = rng.below(other.len() + 1);
            input.truncate(at);
            input.extend_from_slice(&other[from..]);
        }
    }
}
