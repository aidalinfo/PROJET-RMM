#!/bin/sh
# Captures de la console pour la landing, de bout en bout, dans un job Sève à service `postgres`
# (DATABASE_URL fournie par le service) : base amorcée, console construite et servie, captures.
# Appelé par .seve/workflows/landing-captures.yml ; sortie dans dist/captures/.
set -eu

# Valeurs FACTICES, propres à ce job jetable (même principe que l'aperçu, .seve/config.yml).
export BETTER_AUTH_URL=http://127.0.0.1:3000
export BETTER_AUTH_SECRET=captures-landing-secret-factice-jamais-en-production-00
export RMM_SEED_PASSWORD=Captures-Landing-2026!
export NUXT_PUBLIC_RMM_API_BASE=''
export NUXT_TELEMETRY_DISABLED=1

# playwright-core 1.64.0 : celui du Chromium déjà présent sur les runners (révision 1248), installé
# hors du dépôt (aucune dépendance ajoutée au workspace).
PW="$HOME/landing-captures-pw"
npm install --silent --no-save --no-package-lock --prefix "$PW" playwright-core@1.64.0 >&2
export PLAYWRIGHT_CORE="$PW/node_modules/playwright-core"

pnpm --filter @rmm/console db:migrate
pnpm --filter @rmm/console db:seed
NODE_OPTIONS=--max-old-space-size=6144 pnpm --filter @rmm/console exec nuxt build > "$HOME/build.log" 2>&1 || { tail -n 60 "$HOME/build.log" >&2; exit 1; }

PORT=3000 HOST=127.0.0.1 NODE_ENV=production node apps/console/.output/server/index.mjs > "$HOME/console.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
i=0
until node -e "fetch('http://127.0.0.1:3000/login').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"; do
  i=$((i + 1))
  if [ "$i" -gt 60 ]; then cat "$HOME/console.log" >&2; echo "la console ne démarre pas" >&2; exit 1; fi
  sleep 1
done

node tools/landing-captures/capture.mjs --base http://127.0.0.1:3000 --out dist/captures ${CAPTURES_ONLY:+--only "$CAPTURES_ONLY"}
ls -la dist/captures
