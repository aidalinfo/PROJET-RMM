#!/bin/sh
# Captures avant/après de la console, de bout en bout, dans un job Sève à service `postgres` (DATABASE_URL
# fournie par le service) : base migrée et amorcée une fois, puis, pour chaque version, console construite,
# servie et capturée (tools/console-captures/capture.mjs).
#   - « après » : l'arbre du job (snapshot de la tâche ou commit visé) ;
#   - « avant » : CAPTURES_AVANT (commit), par défaut le dernier commit qui n'est pas un snapshot Sève,
#     c'est-à-dire la base de la tâche. Extrait dans un worktree à part, avec ses propres dépendances.
# Appelé par .seve/workflows/console-captures.yml ; sortie dans dist/captures/{avant,apres}/.
set -eu

# Valeurs FACTICES, propres à ce job jetable (même principe que l'aperçu, .seve/config.yml).
export BETTER_AUTH_URL=http://127.0.0.1:3000
export BETTER_AUTH_SECRET=captures-console-secret-factice-jamais-en-production-00
export RMM_SEED_PASSWORD=Captures-Console-2026!
export NUXT_PUBLIC_RMM_API_BASE=''
export NUXT_TELEMETRY_DISABLED=1

# playwright-core 1.64.0 : celui du Chromium déjà présent sur les runners (révision 1248), installé hors
# du dépôt (aucune dépendance ajoutée au workspace).
PW="$HOME/console-captures-pw"
npm install --silent --no-save --no-package-lock --prefix "$PW" playwright-core@1.64.0 >&2
export PLAYWRIGHT_CORE="$PW/node_modules/playwright-core"

ROOT=$(pwd)
OUT="$ROOT/dist/captures"
mkdir -p "$OUT"

# Les lots de la refonte ne touchent pas au schéma : une seule base pour les deux versions.
pnpm --filter @rmm/console db:migrate
pnpm --filter @rmm/console db:seed

# capture <dossier du dépôt> <port> <sortie>
capture() {
  dir=$1 port=$2 dest=$3
  (cd "$dir" && NODE_OPTIONS=--max-old-space-size=6144 pnpm --filter @rmm/console exec nuxt build > "$HOME/build-$port.log" 2>&1) \
    || { tail -n 60 "$HOME/build-$port.log" >&2; exit 1; }
  BETTER_AUTH_URL="http://127.0.0.1:$port" PORT=$port HOST=127.0.0.1 NODE_ENV=production \
    node "$dir/apps/console/.output/server/index.mjs" > "$HOME/console-$port.log" 2>&1 &
  server=$!
  i=0
  until node -e "fetch('http://127.0.0.1:$port/login').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"; do
    i=$((i + 1))
    if [ "$i" -gt 90 ]; then cat "$HOME/console-$port.log" >&2; echo "la console ne démarre pas ($dir)" >&2; exit 1; fi
    sleep 1
  done
  # L'outil de captures est toujours celui de l'arbre du job (le commit « avant » ne l'a pas forcément).
  node "$ROOT/tools/console-captures/capture.mjs" --base "http://127.0.0.1:$port" --out "$dest" ${CAPTURES_ONLY:+--only "$CAPTURES_ONLY"} \
    || { kill "$server" 2>/dev/null || true; exit 1; }
  kill "$server" 2>/dev/null || true
  wait "$server" 2>/dev/null || true
}

echo "== après : $(git log -1 --format='%h %s')"
capture "$ROOT" 3000 "$OUT/apres"

AVANT=${CAPTURES_AVANT:-$(git log --format='%H %s' | grep -v ' seve snapshot ' | head -n 1 | cut -d' ' -f1)}
echo "== avant : $(git log -1 --format='%h %s' "$AVANT")"
WT="$HOME/console-avant"
git worktree add --detach "$WT" "$AVANT" >&2
trap 'git -C "$ROOT" worktree remove --force "$WT" 2>/dev/null || true' EXIT
(cd "$WT" && pnpm install --frozen-lockfile --ignore-scripts --store-dir "$HOME/.pnpm-store-avant" >&2 && pnpm rebuild esbuild vue-demi >&2)
capture "$WT" 3001 "$OUT/avant"

ls -la "$OUT/apres" "$OUT/avant"
