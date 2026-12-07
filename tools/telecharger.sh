#!/bin/sh
# Téléchargement vérifié, partagé par les scripts de la CI (tools/audit-dependances.sh,
# tools/analyse-secrets.sh, tools/seve-cargo.sh). À charger par `. tools/telecharger.sh`.
#
#   telecharger <url> <fichier de sortie> <SHA-256 attendu>
#
# Aucun outil n'est exécuté sans empreinte figée dans le dépôt (CDC S12, issue #40) : un fichier dont le
# SHA-256 diffère est supprimé et le script s'arrête. Pas de curl sur les runners : node fait la requête.
telecharger() {
  [ "$#" -eq 3 ] || { echo "usage : telecharger <url> <sortie> <sha256>" >&2; exit 2; }
  printf '%s\n' "$3" | grep -Eqx '[0-9a-f]{64}' || { echo "SHA-256 mal formé pour $1" >&2; exit 2; }
  # shellcheck disable=SC2016 # code JavaScript, rien à développer
  node -e '
    const [url, out] = process.argv.slice(1);
    (async () => {
      const r = await fetch(url);
      if (!r.ok) throw new Error(`${url} : HTTP ${r.status}`);
      require("node:fs").writeFileSync(out, Buffer.from(await r.arrayBuffer()));
    })().catch((e) => { console.error(e.message); process.exit(1); });
  ' "$1" "$2"
  if ! echo "$3  $2" | sha256sum -c - > /dev/null 2>&1; then
    rm -f "$2"
    echo "SHA-256 inattendu : $1" >&2
    exit 1
  fi
}
