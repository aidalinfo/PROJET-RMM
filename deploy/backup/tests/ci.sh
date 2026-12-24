#!/bin/sh
# Job CI des scripts de sauvegarde (Linux amd64, sans docker) : télécharge age et shellcheck (versions
# et SHA-256 figés, par node : pas de curl sur les runners), lance shellcheck puis tests/run.sh.
#
#   sh deploy/backup/tests/ci.sh
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
tools=$(mktemp -d)
trap 'rm -rf "$tools"' EXIT

AGE_URL=https://github.com/FiloSottile/age/releases/download/v1.2.1/age-v1.2.1-linux-amd64.tar.gz
AGE_SHA256=7df45a6cc87d4da11cc03a539a7470c15b1041ab2b396af088fe9990f7c79d50
SHELLCHECK_URL=https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.x86_64.tar.xz
SHELLCHECK_SHA256=8c3be12b05d5c177a04c29e3c78ce89ac86f1595681cab149b65b97c4e227198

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

fetch "$AGE_URL" "$tools/age.tar.gz" "$AGE_SHA256"
fetch "$SHELLCHECK_URL" "$tools/shellcheck.tar.xz" "$SHELLCHECK_SHA256"
tar -xzf "$tools/age.tar.gz" -C "$tools"
tar -xJf "$tools/shellcheck.tar.xz" -C "$tools"
mkdir -p "$tools/bin"
mv "$tools/age/age" "$tools/age/age-keygen" "$tools/shellcheck-v0.11.0/shellcheck" "$tools/bin/"
PATH="$tools/bin:$PATH"
export PATH
age --version
shellcheck --version | sed -n 's/^version: /shellcheck /p'

# Essai réel (reel.sh, lancé par deploiement.yml) : vérifié ici à la lecture seulement.
shellcheck --shell=sh "$root/deploy/backup/tests/reel.sh" "$root/deploy/backup/tests/docker-postgres.sh"

cd "$root"
shellcheck --shell=sh --external-sources --source-path=SCRIPTDIR \
  deploy/backup/lib.sh deploy/backup/sauvegarder.sh deploy/backup/verifier.sh \
  deploy/backup/restaurer.sh deploy/backup/migrer-paquets.sh deploy/backup/tests/run.sh \
  deploy/backup/tests/faux-docker.sh deploy/backup/tests/faux-pg_restore.sh \
  deploy/backup/tests/ci.sh
echo "shellcheck : aucun avertissement"
sh deploy/backup/tests/run.sh
