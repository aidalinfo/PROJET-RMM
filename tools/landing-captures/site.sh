#!/bin/sh
# Captures avant/après du site de la landing (issue #178), ordinateur et téléphone : aucun service, aucune
# construction. « Avant » : apps/landing du commit SITE_CAPTURES_AVANT (par défaut, le dernier commit qui
# n'est pas un instantané de tâche Sève, c'est-à-dire la base de la tâche). Sortie : dist/site-captures/.
# Appelé par .seve/workflows/landing-site-captures.yml.
set -eu

avant_ref="${SITE_CAPTURES_AVANT:-$(git log --format=%H --invert-grep --grep='^seve snapshot' -1)}"
echo "avant : $avant_ref" >&2

# playwright-core 1.64.0 : celui du Chromium déjà présent sur les runners (révision 1248), installé
# hors du dépôt (aucune dépendance ajoutée au workspace), comme run.sh.
PW="$HOME/landing-captures-pw"
npm install --silent --no-save --no-package-lock --prefix "$PW" playwright-core@1.64.0 >&2
export PLAYWRIGHT_CORE="$PW/node_modules/playwright-core"

avant="$HOME/site-avant"
rm -rf "$avant" && mkdir -p "$avant"
git archive "$avant_ref" apps/landing | tar -x -C "$avant"

rm -rf dist/site-captures
node tools/landing-captures/site.mjs --avant "$avant/apps/landing" --apres apps/landing --out dist/site-captures
