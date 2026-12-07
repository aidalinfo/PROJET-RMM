#!/bin/sh
# Lance une commande cargo dans un job `seve run`, où l'hôte n'a pas de Rust : installe une toolchain
# minimale jetable (version de rust-toolchain.toml) dans le TMPDIR du job, puis exécute la commande.
# Usage : seve run -- 'sh tools/seve-cargo.sh generate-lockfile && cat Cargo.lock'
#
# rustup-init est figé par version et SHA-256 (issue #40) : ce script régénère Cargo.lock, ensuite
# engagé. Mise à jour : version publiée depuis au moins deux semaines, empreinte lue dans
# https://static.rust-lang.org/rustup/archive/<version>/x86_64-unknown-linux-gnu/rustup-init.sha256
set -eu
RUSTUP_VERSION=1.28.2
RUSTUP_SHA256=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c

. "$(dirname "$0")/telecharger.sh"
base="${TMPDIR:-/tmp}/seve-rust"
export RUSTUP_HOME="$base/rustup" CARGO_HOME="$base/cargo"
if [ ! -x "$CARGO_HOME/bin/cargo" ]; then
  mkdir -p "$base"
  telecharger "https://static.rust-lang.org/rustup/archive/$RUSTUP_VERSION/x86_64-unknown-linux-gnu/rustup-init" \
    "$base/rustup-init" "$RUSTUP_SHA256"
  chmod 0755 "$base/rustup-init"
  channel=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)
  "$base/rustup-init" -y --quiet --no-modify-path --profile minimal --default-toolchain "$channel" >&2
fi
exec "$CARGO_HOME/bin/cargo" "$@"
