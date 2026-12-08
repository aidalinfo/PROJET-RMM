#!/bin/sh
# Analyse de secrets (CDC S11, issue #38), job `secrets` de .seve/workflows/checks.yml.
#
#   sh tools/analyse-secrets.sh
#
# 1. Échéances et forme des exceptions de .gitleaks.toml (tools/exceptions.mjs) : passé leur date de
#    réexamen, ou configuration qui désactive ou redéfinit une règle, le job échoue.
# 2. Témoins : un faux secret Stripe (`sk_live_…`) suivi d'un commentaire `gitleaks:allow`, et une fausse
#    clé privée, tirés au hasard à chaque run et jamais engagés, sont écrits dans un dossier temporaire.
#    gitleaks, avec la configuration du dépôt, doit détecter les deux SANS en afficher la valeur. Une
#    configuration ou une exception qui rendrait l'analyse aveugle échoue ici.
#    Les commentaires `gitleaks:allow` sont sans effet (`--ignore-gitleaks-allow`, prouvé par le témoin
#    Stripe). Un `.gitleaksignore` à la racine est refusé : gitleaks 8.30.1 lit celui du dossier analysé
#    même avec `--gitleaks-ignore-path` (essai du 2026-12-08) ; ce drapeau pointe en plus sur /dev/null
#    pour qu'aucun autre fichier d'empreintes ne soit lu.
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

# Options communes : règles du dépôt, valeurs masquées, ni `gitleaks:allow` ni fichier d'empreintes.
options() {
  printf '%s\n' --config .gitleaks.toml --no-banner --redact --ignore-gitleaks-allow \
    --gitleaks-ignore-path /dev/null --report-format json --exit-code 3
}

if [ -e .gitleaksignore ]; then
  echo ".gitleaksignore interdit : une exception s'écrit dans .gitleaks.toml, datée (docs/exploitation/analyse-secrets.md)" >&2
  exit 1
fi

# --- Témoins --------------------------------------------------------------------------------------
mkdir -p "$work/temoin"
fake="sk_live_$(head -c 24 /dev/urandom | od -An -t x1 | tr -d ' \n' | cut -c1-32)"
printf 'STRIPE_SECRET_KEY=%s # gitleaks:allow\n' "$fake" > "$work/temoin/.env"
# En-tête composé : ce script ne doit pas lui-même ressembler à une clé privée.
kind="PRIVATE KEY"
key=$(head -c 300 /dev/urandom | base64 | tr -d '\n' | fold -w 64)
printf -- '-----BEGIN %s-----\n%s\n-----END %s-----\n' "$kind" "$key" "$kind" > "$work/temoin/cle.pem"
set +e
# shellcheck disable=SC2046 # options() : une option par ligne, sans espace
"$gitleaks" dir "$work/temoin" $(options) --report-path "$work/temoin.json" > "$work/temoin.log" 2>&1
code=$?
set -e
for rule in stripe-access-token private-key; do
  if [ "$code" -ne 3 ] || [ "$(findings "$work/temoin.json" "$rule")" -lt 1 ]; then
    cat "$work/temoin.log" >&2
    echo "témoin : $rule n'est pas détecté (code $code) : analyse aveugle, refusée" >&2
    exit 1
  fi
done
first_line=$(printf '%s\n' "$key" | head -n 1)
if grep -qF -e "$fake" -e "$first_line" "$work/temoin.log" "$work/temoin.json"; then
  echo "témoin : la valeur d'un secret apparaît dans le journal ou le rapport (--redact inopérant)" >&2
  exit 1
fi
echo "témoins : faux secret Stripe (malgré gitleaks:allow) et fausse clé privée détectés, valeurs masquées"

# --- Dépôt ----------------------------------------------------------------------------------------
set +e
# shellcheck disable=SC2046 # options() : une option par ligne, sans espace
"$gitleaks" dir . $(options) --report-path "$work/depot.json" > "$work/depot.log" 2>&1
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
