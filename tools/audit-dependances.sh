#!/bin/sh
# Audit des dépendances (CDC S12), job `audit` de .seve/workflows/checks.yml.
#
#   sh tools/audit-dependances.sh rust   # Cargo.lock contre la base RustSec (cargo-audit)
#   sh tools/audit-dependances.sh npm    # dépendances de production, vulnérabilités high et critical
#   sh tools/audit-dependances.sh graphe # crates des exceptions hors du graphe compilé (cargo requis)
#
# Échoue sur toute vulnérabilité connue non couverte par une exception versionnée, et si la base
# d'avis ou le registre est injoignable (jamais de vert par défaut). Exceptions : .cargo/audit.toml
# (Rust), `auditConfig` de pnpm-workspace.yaml (npm) ; voir docs/exploitation/audit-dependances.md.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
. tools/telecharger.sh

# Binaire précompilé (musl, statique) : pas de chaîne Rust ni de compilation dans la gate.
# Mise à jour : nouvelle version et SHA-256 relevés sur la page de publication de rustsec/rustsec.
CARGO_AUDIT_VERSION=0.23.0
CARGO_AUDIT_SHA256=4f01c74ed84b2dffd0b1d37012a62cdf2a92c96e25bdf8eec7fcc0d4d3eb7811
CARGO_AUDIT_URL="https://github.com/rustsec/rustsec/releases/download/cargo-audit%2Fv$CARGO_AUDIT_VERSION/cargo-audit-x86_64-unknown-linux-musl-v$CARGO_AUDIT_VERSION.tgz"

# Crate absent du graphe résolu de "$1" (manifeste de workspace) : toutes cibles, toutes sortes de
# dépendances (normales, de construction, de développement), fonctionnalités telles qu'activées.
# `cargo tree -i` n'écrit rien sur la sortie standard pour un crate inscrit au verrou mais non compilé
# (« nothing to print »), et sort en 101 pour un crate absent du verrou : les deux cas sont « absent ».
# Toute autre erreur (verrou périmé, registre injoignable) fait échouer : jamais de vert par défaut.
crate_absent() {
  manifest=$1 crate=$2
  shift 2
  err=$(mktemp)
  if graph=$(cargo tree --manifest-path "$manifest" --target all -e all -i "$crate" --prefix none "$@" 2> "$err"); then
    rm -f "$err"
    [ -z "$graph" ] && return 0
    echo "$crate est dans le graphe résolu :" >&2
    printf '%s\n' "$graph" | head -n 20 >&2
    return 1
  fi
  if grep -q 'did not match any packages' "$err"; then rm -f "$err"; return 0; fi
  cat "$err" >&2
  rm -f "$err"
  echo "cargo tree a échoué pour $crate" >&2
  exit 1
}

# Garde des exceptions de .cargo/audit.toml (issue #41), fondée sur le graphe résolu par Cargo et non
# sur le texte des manifestes : `[dependencies.sqlx]`, une dépendance directe à sqlx-sqlite, une
# fonctionnalité activée par un autre crate… sont vues. Chaque avis ignoré nomme son crate ; il doit
# rester hors du graphe compilé, sinon l'exception n'est plus justifiée. Lancée dans le job `rust-lint`
# (Rust présent), pas dans le job `audit`.
#
# La garde est d'abord rejouée sur un workspace témoin (crates locaux, hors ligne) : sans la
# fonctionnalité, le crate témoin est absent ; avec elle, il doit être détecté. Une garde qui ne
# détecterait plus rien échoue ici au lieu de laisser passer une exception périmée.
audit_graph() {
  fixture=$(mktemp -d)
  # Le crate témoin est HORS du workspace (un chemin intérieur en ferait un membre) : il n'entre dans le
  # graphe que par la fonctionnalité facultative de `top`.
  mkdir -p "$fixture/ws/top/src" "$fixture/temoin/src"
  printf '%s\n' '[workspace]' 'members = ["top"]' 'resolver = "2"' > "$fixture/ws/Cargo.toml"
  printf '%s\n' '[package]' 'name = "top"' 'version = "0.1.0"' 'edition = "2021"' \
    '[dependencies]' 'temoin = { path = "../../temoin", optional = true }' > "$fixture/ws/top/Cargo.toml"
  printf '%s\n' '[package]' 'name = "temoin"' 'version = "0.1.0"' 'edition = "2021"' > "$fixture/temoin/Cargo.toml"
  : > "$fixture/ws/top/src/lib.rs"
  : > "$fixture/temoin/src/lib.rs"
  crate_absent "$fixture/ws/Cargo.toml" temoin --offline \
    || { echo "garde du graphe : faux positif sur le témoin sans fonctionnalité" >&2; exit 1; }
  if crate_absent "$fixture/ws/Cargo.toml" temoin --offline --features top/temoin 2> /dev/null; then
    echo "garde du graphe : le témoin activé n'est pas détecté" >&2
    exit 1
  fi
  rm -rf "$fixture"
  crates=$(node tools/exceptions.mjs crates .cargo/audit.toml)
  [ -n "$crates" ] || { echo "aucun crate lu dans .cargo/audit.toml" >&2; exit 1; }
  for crate in $crates; do
    crate_absent Cargo.toml "$crate" --locked || {
      echo "$crate entre dans le graphe compilé : son exception de .cargo/audit.toml n'est plus justifiée." >&2
      echo "Réexaminer l'avis (docs/exploitation/audit-dependances.md § 3)." >&2
      exit 1
    }
    echo "garde du graphe : $crate hors du graphe compilé, exception toujours justifiée"
  done
}

audit_rust() {
  # Échéances des exceptions (« réexamen avant le … ») : passé ce jour, l'audit échoue.
  node tools/exceptions.mjs audit .cargo/audit.toml pnpm-workspace.yaml
  tools=$(mktemp -d)
  trap 'rm -rf "$tools"' EXIT
  telecharger "$CARGO_AUDIT_URL" "$tools/cargo-audit.tgz" "$CARGO_AUDIT_SHA256"
  tar -xzf "$tools/cargo-audit.tgz" -C "$tools"
  bin="$tools/cargo-audit-x86_64-unknown-linux-musl-v$CARGO_AUDIT_VERSION/cargo-audit"
  "$bin" audit --version
  # Base RustSec clonée à neuf à chaque run (dépôt GitHub, port 443). Lit .cargo/audit.toml.
  # Les avis « unmaintained » et « yanked » restent des avertissements, non bloquants.
  "$bin" audit --file Cargo.lock --db "$tools/advisory-db"
}

audit_npm() {
  pnpm --version
  # --prod : ce qui part dans l'image de la console. Code non nul aussi si le registre ne répond pas.
  pnpm audit --prod --audit-level high
}

case "${1:-}" in
  rust) audit_rust ;;
  npm) audit_npm ;;
  graphe) audit_graph ;;
  *) echo "usage : sh tools/audit-dependances.sh rust|npm|graphe" >&2; exit 2 ;;
esac
