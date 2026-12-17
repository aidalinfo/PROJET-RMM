#!/bin/sh
# Job CI de l'installation en une commande (deploy/install.sh, issue #209 ; Linux amd64, sans démon
# docker) : télécharge shellcheck et le binaire docker compose autonome (versions et SHA-256 figés, par
# node : pas de curl sur les runners), lance shellcheck, puis tests/run.sh, dont `docker compose config`
# avec les noms d'hôte par défaut ET libres.
#
#   sh deploy/tests/ci.sh
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
tools=$(mktemp -d)
trap 'rm -rf "$tools"' EXIT

SHELLCHECK_URL=https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.x86_64.tar.xz
SHELLCHECK_SHA256=8c3be12b05d5c177a04c29e3c78ce89ac86f1595681cab149b65b97c4e227198
COMPOSE_URL=https://github.com/docker/compose/releases/download/v5.8.0/docker-compose-linux-x86_64
COMPOSE_SHA256=b8840f5008c447f41fce0a57ae3adeab42c89b1eb6e6012524bcabbfb4ffbaf6

fetch() {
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

fetch "$SHELLCHECK_URL" "$tools/shellcheck.tar.xz" "$SHELLCHECK_SHA256"
fetch "$COMPOSE_URL" "$tools/docker-compose" "$COMPOSE_SHA256"
tar -xJf "$tools/shellcheck.tar.xz" -C "$tools"
mkdir -p "$tools/bin"
mv "$tools/shellcheck-v0.11.0/shellcheck" "$tools/bin/"
chmod 755 "$tools/docker-compose"
PATH="$tools/bin:$PATH"
export PATH
shellcheck --version | sed -n 's/^version: /shellcheck /p'
"$tools/docker-compose" version

cd "$root"
shellcheck --shell=sh --external-sources --source-path=SCRIPTDIR \
  deploy/install.sh deploy/tests/run.sh deploy/tests/faux-docker.sh deploy/tests/ci.sh \
  deploy/compose/generate-secrets.sh
echo "shellcheck : aucun avertissement"
RMM_TEST_COMPOSE="$tools/docker-compose" sh deploy/tests/run.sh
