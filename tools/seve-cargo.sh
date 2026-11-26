#!/bin/sh
# Lance une commande cargo dans un job `seve run`, où l'hôte n'a pas de Rust : installe une toolchain
# minimale jetable (version de rust-toolchain.toml) dans le TMPDIR du job, puis exécute la commande.
# Usage : seve run -- 'sh tools/seve-cargo.sh generate-lockfile && cat Cargo.lock'
set -eu
base="${TMPDIR:-/tmp}/seve-rust"
export RUSTUP_HOME="$base/rustup" CARGO_HOME="$base/cargo"
if [ ! -x "$CARGO_HOME/bin/cargo" ]; then
  mkdir -p "$base"
  node -e '
    const [url, out] = process.argv.slice(1)
    fetch(url).then(async (r) => {
      if (!r.ok) throw new Error(`HTTP ${r.status} sur ${url}`)
      require("node:fs").writeFileSync(out, Buffer.from(await r.arrayBuffer()), { mode: 0o755 })
    }).catch((e) => { console.error(e); process.exit(1) })
  ' "https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init" "$base/rustup-init"
  channel=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)
  "$base/rustup-init" -y --quiet --no-modify-path --profile minimal --default-toolchain "$channel" >&2
fi
exec "$CARGO_HOME/bin/cargo" "$@"
