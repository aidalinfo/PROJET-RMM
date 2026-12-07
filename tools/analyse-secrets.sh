#!/bin/sh
# Analyse de secrets (CDC S11, issue #38), job `secrets` de .seve/workflows/checks.yml.
#
#   sh tools/analyse-secrets.sh
#
# 1. Échéances des exceptions de .gitleaks.toml (tools/exceptions.mjs) : passé leur date de réexamen,
#    le job échoue.
# 2. Témoin : un faux secret Stripe (`sk_live_…`, tiré au hasard à chaque run, jamais engagé) est
#    écrit dans un dossier temporaire. gitleaks, avec la configuration du dépôt, doit le détecter SANS en
#    afficher la valeur. Une configuration ou une exception qui rendrait l'analyse aveugle échoue ici.
# 3. Arbre du dépôt (fichiers suivis et non suivis, hors dossiers ignorés par défaut de gitleaks) : tout
#    secret non couvert par une exception fait échouer le job. Valeurs masquées dans le journal.
# Échec fermé : binaire injoignable ou d'empreinte inattendue, rapport illisible → échec.
# Doc : docs/exploitation/analyse-secrets.md.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
. tools/telecharger.sh

# Binaire précompilé de la publication officielle gitleaks/gitleaks, version et SHA-256 figés.
# Mise à jour : version publiée depuis au moins deux semaines ; empreinte dans le fichier
# gitleaks_<version>_checksums.txt de la publication.
GITLEAKS_VERSION=8.30.1
GITLEAKS_SHA256=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
GITLEAKS_URL="https://github.com/gitleaks/gitleaks/releases/download/v$GITLEAKS_VERSION/gitleaks_${GITLEAKS_VERSION}_linux_x64.tar.gz"

node tools/exceptions.mjs gitleaks .gitleaks.toml

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
telecharger "$GITLEAKS_URL" "$work/gitleaks.tgz" "$GITLEAKS_SHA256"
tar -xzf "$work/gitleaks.tgz" -C "$work" gitleaks
gitleaks="$work/gitleaks"
"$gitleaks" version

# Nombre de constats d'une règle dans un rapport JSON (`-` : toutes règles).
findings() {
  node -e '
    const [file, rule] = process.argv.slice(1);
    const r = JSON.parse(require("node:fs").readFileSync(file, "utf8"));
    console.log(r.filter((f) => rule === "-" || f.RuleID === rule).length);
  ' "$1" "$2"
}

# --- Témoin ---------------------------------------------------------------------------------------
mkdir -p "$work/temoin"
fake="sk_live_$(head -c 24 /dev/urandom | od -An -t x1 | tr -d ' \n' | cut -c1-32)"
printf 'STRIPE_SECRET_KEY=%s\n' "$fake" > "$work/temoin/.env"
set +e
"$gitleaks" dir "$work/temoin" --config .gitleaks.toml --no-banner --redact \
  --report-format json --report-path "$work/temoin.json" --exit-code 3 > "$work/temoin.log" 2>&1
code=$?
set -e
if [ "$code" -ne 3 ] || [ "$(findings "$work/temoin.json" stripe-access-token)" -lt 1 ]; then
  cat "$work/temoin.log" >&2
  echo "témoin : le faux secret Stripe n'est pas détecté (code $code) : analyse aveugle, refusée" >&2
  exit 1
fi
if grep -qF "$fake" "$work/temoin.log" "$work/temoin.json"; then
  echo "témoin : la valeur du secret apparaît dans le journal ou le rapport (--redact inopérant)" >&2
  exit 1
fi
echo "témoin : faux secret Stripe détecté, valeur masquée"

# --- Dépôt ----------------------------------------------------------------------------------------
set +e
"$gitleaks" dir . --config .gitleaks.toml --no-banner --redact \
  --report-format json --report-path "$work/depot.json" --exit-code 3 > "$work/depot.log" 2>&1
code=$?
set -e
cat "$work/depot.log"
case "$code" in
  0) echo "aucun secret détecté dans l'arbre du dépôt" ;;
  3)
    node -e '
      for (const f of require(process.argv[1]))
        console.error(`${f.File}:${f.StartLine} : ${f.RuleID} (empreinte ${f.Fingerprint})`);
    ' "$work/depot.json"
    echo "$(findings "$work/depot.json" -) secret(s) détecté(s). Un vrai secret se RÉVOQUE puis se retire ;" >&2
    echo "une valeur factice s'ajoute à .gitleaks.toml (docs/exploitation/analyse-secrets.md)." >&2
    exit 1
    ;;
  *) echo "gitleaks a échoué (code $code)" >&2; exit 1 ;;
esac
