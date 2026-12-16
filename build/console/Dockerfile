# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Image de la console (apps/console) : Nuxt construit (`nuxt build`) et servi par Node
# (.output/server/index.mjs), compte non root, linux/amd64 et linux/arm64.
# Doc : docs/exploitation/installation.md.
#
#   docker buildx build -f build/console/Dockerfile --platform linux/amd64,linux/arm64 -t rmm-console .
#
# La construction (JavaScript) tourne une seule fois sur la plateforme de l'hôte ($BUILDPLATFORM) ;
# l'étape finale ne fait que copier (aucun RUN), sans émulation. Un module natif (.node) dans la sortie
# la rendrait propre à l'architecture de l'hôte : la construction le refuse.
#
# Aucun secret n'est nécessaire ni copié (BETTER_AUTH_SECRET, DATABASE_URL… sont lus au démarrage).
# Commandes de l'image (build/console/rmm-console.mjs) : `serve` (défaut), `db:migrate`, `db:seed`.

ARG NODE_IMAGE=node:24.22.3-trixie-slim@sha256:4d00acb4bcc42c454c4eb801526f7ad7f772ea3bd4fd168c5cc2e384abcbb9d4

FROM --platform=$BUILDPLATFORM ${NODE_IMAGE} AS builder

# Le build Nuxt (Vite, Nitro, Tailwind) demande plusieurs Go de tas.
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 \
    NUXT_TELEMETRY_DISABLED=1 \
    CI=1 \
    NODE_OPTIONS=--max-old-space-size=6144
# pnpm de `packageManager` (package.json), par corepack.
WORKDIR /src
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
RUN corepack enable && pnpm --version
# Dépendances téléchargées d'après le seul fichier de verrouillage (couche réutilisée tant qu'il ne change pas).
# Le magasin pnpm vit dans les couches de l'étape `builder` (jamais livrée), PAS dans un montage de cache
# BuildKit : un tel cache est un état mutable partagé entre constructions, qu'un autre run pourrait
# réécrire et qui entrerait dans l'image livrée (issue #10, tools/entrees-figees.test.mjs le refuse).
RUN pnpm fetch --frozen-lockfile --store-dir /pnpm/store

COPY apps/console ./apps/console
COPY packages ./packages
COPY build/console ./build/console
RUN pnpm install --offline --frozen-lockfile --store-dir /pnpm/store

# Construction SANS RÉSEAU (`--network=none`) : polices et icônes viennent du dépôt et des paquets
# installés ; un module qui voudrait joindre un service tiers (Google Fonts, API Iconify…) fait échouer
# l'image au lieu de la rendre dépendante d'un réseau (tests/unit/offline-build.spec.ts de la console).
RUN --network=none set -eu; \
    start=$(date +%s); \
    pnpm --filter @rmm/console exec nuxt build; \
    echo "nuxt build : $(( $(date +%s) - start )) s"; \
    node build/console/check-fonts.mjs apps/console/.output; \
    node build/console/bundle-scripts.mjs /out/scripts; \
    natives=$(find apps/console/.output -name '*.node' | head -20); \
    if [ -n "${natives}" ]; then \
      echo "modules natifs dans la sortie (image non portable entre architectures) :" >&2; \
      echo "${natives}" >&2; \
      exit 1; \
    fi; \
    cp -r apps/console/.output /out/.output; \
    du -sh /out/.output /out/scripts

# Étape finale : Node seul, sans shell, sans npm (moins de surface et de vulnérabilités), compte
# « nonroot » (65532).
FROM gcr.io/distroless/nodejs24-debian13:nonroot@sha256:675c532423b908f9e56f9d60a4e62309b63cd2a3175acb90a46b96f7ee68e121 AS runtime

ARG GIT_COMMIT=unknown
LABEL org.opencontainers.image.title="rmm-console" \
      org.opencontainers.image.description="Console de la plateforme RMM (Nuxt, Better Auth)" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      org.opencontainers.image.source="https://github.com/aidalinfo/PROJET-RMM" \
      org.opencontainers.image.revision="${GIT_COMMIT}"

ENV NODE_ENV=production \
    NUXT_TELEMETRY_DISABLED=1 \
    HOST=0.0.0.0 \
    PORT=3000
WORKDIR /app
# Fichiers à root, en lecture seule pour le compte du service.
COPY --from=builder /out/ /app/
COPY build/console/rmm-console.mjs /app/rmm-console.mjs
USER 65532:65532
EXPOSE 3000
ENTRYPOINT ["/nodejs/bin/node", "/app/rmm-console.mjs"]
CMD ["serve"]

# Essai de fumée (cible `smoke`, construite par .seve/workflows/images.yml pour la plateforme de l'hôte) :
# point d'entrée et démarrage de la console dans l'image finale elle-même.
FROM runtime AS smoke
COPY build/console/smoke.mjs /tmp/smoke.mjs
RUN ["/nodejs/bin/node", "/tmp/smoke.mjs"]

# Image par défaut (dernière étape).
FROM runtime
