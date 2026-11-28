#!/bin/sh
# Audit des dépendances (CDC S12), job `audit` de .seve/workflows/checks.yml.
#
#   sh tools/audit-dependances.sh rust   # Cargo.lock contre la base RustSec (cargo-audit)
#   sh tools/audit-dependances.sh npm    # dépendances de production, vulnérabilités high et critical
#
# Échoue sur toute vulnérabilité connue non couverte par une exception versionnée, et si la base
# d'avis ou le registre est injoignable (jamais de vert par défaut). Exceptions : .cargo/audit.toml
# (Rust), `auditConfig` de pnpm-workspace.yaml (npm) ; voir docs/exploitation/audit-dependances.md.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

# Binaire précompilé (musl, statique) : pas de chaîne Rust ni de compilation dans la gate.
# Mise à jour : nouvelle version et SHA-256 relevés sur la page de publication de rustsec/rustsec.
CARGO_AUDIT_VERSION=0.23.0
CARGO_AUDIT_SHA256=4f01c74ed84b2dffd0b1d37012a62cdf2a92c96e25bdf8eec7fcc0d4d3eb7811
CARGO_AUDIT_URL="https://github.com/rustsec/rustsec/releases/download/cargo-audit%2Fv$CARGO_AUDIT_VERSION/cargo-audit-x86_64-unknown-linux-musl-v$CARGO_AUDIT_VERSION.tgz"

fetch() {
  # Pas de curl sur les runners : téléchargement par node, empreinte vérifiée.
  # shellcheck disable=SC2016 # code JavaScript, rien à développer
  node -e '
    const [url, out] = process.argv.slice(1);
    (async () => {
      const r = await fetch(url);
      if (!r.ok) throw new Error(`${url} : HTTP ${r.status}`);
      require("node:fs").writeFileSync(out, Buffer.from(await r.arrayBuffer()));
    })().catch((e) => { console.error(e.message); process.exit(1); });
  ' "$1" "$2"
  echo "$3  $2" | sha256sum -c - > /dev/null || { echo "SHA-256 inattendu : $1" >&2; exit 1; }
}

# Les exceptions de .cargo/audit.toml (avis sur sqlx-sqlite et sqlx-mysql) ne valent que tant que
# sqlx n'active ni SQLite ni MySQL : ces crates sont alors inscrits dans Cargo.lock sans être compilés.
# Si une fonctionnalité `sqlite`, `mysql` ou `any` apparaît, l'exception devient fausse : on échoue.
# Code de sortie 1 et message si un manifeste de "$1"/crates/*/Cargo.toml active ces fonctionnalités.
sqlx_features_ok() {
  for manifest in "$1"/crates/*/Cargo.toml; do
    # Déclaration `sqlx = …` jusqu'à la fermeture de ses crochets et accolades.
    block=$(awk '
      /^sqlx[[:space:]]*=/ { on = 1 }
      on {
        print
        depth += gsub(/[[{]/, "&") - gsub(/[]}]/, "&")
        if (depth <= 0) exit
      }' "$manifest")
    if printf '%s\n' "$block" | grep -Eq '"(sqlite|mysql|any)[^"]*"'; then
      echo "$manifest active sqlx avec SQLite, MySQL ou any : les exceptions RUSTSEC-2026-0459 et" >&2
      echo "RUSTSEC-2023-0071 de .cargo/audit.toml ne sont plus justifiées. Réexaminer ces avis." >&2
      return 1
    fi
  done
}

# La garde est rejouée sur deux manifestes témoins avant d'être appliquée au dépôt : une garde qui ne
# détecterait plus rien échoue ici au lieu de laisser passer une exception périmée.
check_sqlx_exceptions() {
  fixture=$(mktemp -d)
  mkdir -p "$fixture/crates/a"
  printf '%s\n' '[dependencies]' 'sqlx = { version = "0.8", features = [' \
    '  "postgres",' '  "migrate",' '] }' > "$fixture/crates/a/Cargo.toml"
  sqlx_features_ok "$fixture" || { echo "garde sqlx : faux positif sur le témoin postgres" >&2; exit 1; }
  printf '%s\n' '[dependencies]' 'sqlx = { version = "0.8", features = [' \
    '  "postgres",' '  "sqlite",' '] }' > "$fixture/crates/a/Cargo.toml"
  if sqlx_features_ok "$fixture" 2> /dev/null; then
    echo "garde sqlx : le témoin sqlite n'est pas détecté" >&2
    exit 1
  fi
  rm -rf "$fixture"
  sqlx_features_ok . || exit 1
  echo "garde sqlx : PostgreSQL seul, exceptions de .cargo/audit.toml toujours justifiées"
}

audit_rust() {
  check_sqlx_exceptions
  tools=$(mktemp -d)
  trap 'rm -rf "$tools"' EXIT
  fetch "$CARGO_AUDIT_URL" "$tools/cargo-audit.tgz" "$CARGO_AUDIT_SHA256"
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
  *) echo "usage : sh tools/audit-dependances.sh rust|npm" >&2; exit 2 ;;
esac
