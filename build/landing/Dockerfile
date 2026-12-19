# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Image de la landing (apps/landing) : fichiers statiques servis par apps/landing/serve.mjs (Node pur, sans
# dépendance), compte non root 65532, port 8080. Publiée au registre Scaleway par .seve/workflows/main.yml
# avec la release du produit (même tag vX.Y.Z que rmm-server et rmm-console), déployée sur le cluster
# ecoprod (rmm.pulsemyit.fr). Ne fait pas partie de l'installation auto-hébergée (deploy/compose).
#
#   docker buildx build -f build/landing/Dockerfile --platform linux/amd64 -t rmm-landing .
#
# Aucune construction : seuls les fichiers publics sont copiés (ni README, ni tests), plus package.json à côté de
# serve.mjs, hors du dossier public (version du produit) ; build/landing/Dockerfile.dockerignore ne doit exclure
# aucune source d'un COPY (apps/landing/tests/image.test.mjs) ;
# ecrans/ : écrans de la console (maquette, données fictives) ; vendor/ : les polices woff2 (vendor/fonts/geist :
# Geist et Geist Mono, licence OFL-1.1), servies par l'image et non par un CDN ni par Google Fonts (issue #103,
# empreintes dans vendor/*/integrity.json).
# en/ : version anglaise ; partage/ : images Open Graph (issue #167). Adresse publique du site : SITE_URL de
# serve.mjs (https://palmi-project.org), surchargeable par LANDING_SITE_URL.
# tests/landing.test.mjs vérifie que la page ne référence rien d'autre.

# Dossier de licences de l'image (issue #257, AGPL-3.0) : LICENSE, NOTICE, COPYRIGHT.txt, SOURCE.txt (code
# source correspondant) et notices des ressources tierces servies (ALTCHA, Geist, Material Symbols) ; la landing
# n'a aucune dépendance npm. Même image Node que la console (build/console/Dockerfile).
FROM --platform=$BUILDPLATFORM node:24.22.3-trixie-slim@sha256:4d00acb4bcc42c454c4eb801526f7ad7f772ea3bd4fd168c5cc2e384abcbb9d4 AS licences
WORKDIR /src
COPY Cargo.toml LICENSE NOTICE ./
COPY build/licences ./build/licences
COPY apps/landing/vendor/altcha/LICENSE.txt ./notices/ALTCHA-MIT.txt
COPY apps/landing/vendor/fonts/geist/LICENSE.txt ./notices/Geist-OFL-1.1.txt
ARG GIT_COMMIT=unknown
ARG SOURCE_REF=
ARG SOURCE_REPOSITORY=
RUN set -eu; \
    GIT_COMMIT="${GIT_COMMIT}" SOURCE_REF="${SOURCE_REF}" SOURCE_REPOSITORY="${SOURCE_REPOSITORY}" sh build/licences/assembler.sh /licenses landing build/landing/Dockerfile \
      notices/ALTCHA-MIT.txt notices/Geist-OFL-1.1.txt build/licences/texts/Apache-2.0.txt

# Page « Code ouvert » (FR et EN) : liens figés sur le commit déployé, repli explicite si inconnu (figer-source.mjs).
COPY apps/landing/open-source/index.html ./pages/open-source/index.html
COPY apps/landing/en/open-source/index.html ./pages/en/open-source/index.html
RUN set -eu; \
    . build/licences/source-lib.sh; \
    cargo_repository=$(sed -n '/^\[workspace.package\]/,/^\[/s/^repository = "\(.*\)"/\1/p' Cargo.toml | head -n 1); \
    version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1); \
    GIT_COMMIT="${GIT_COMMIT}" SOURCE_REF="${SOURCE_REF}" SOURCE_REPOSITORY="${SOURCE_REPOSITORY}" compute_source "${version}" "${cargo_repository%/}" 2>/dev/null; \
    node build/licences/figer-source.mjs "${cargo_repository%/}" "${repository}" "${commit}" pages/open-source/index.html pages/en/open-source/index.html

FROM gcr.io/distroless/nodejs24-debian13:nonroot@sha256:675c532423b908f9e56f9d60a4e62309b63cd2a3175acb90a46b96f7ee68e121 AS runtime

ARG GIT_COMMIT=unknown
LABEL org.opencontainers.image.title="rmm-landing" \
      org.opencontainers.image.description="Landing de PALMI (fichiers statiques)" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      org.opencontainers.image.source="https://github.com/aidalinfo/PROJET-RMM" \
      org.opencontainers.image.revision="${GIT_COMMIT}"

ENV NODE_ENV=production \
    PORT=8080 \
    LANDING_ROOT=/app/public \
    LANDING_CACHE_CONTROL="public, max-age=300"
WORKDIR /app
COPY --from=licences /licenses/ /usr/share/licenses/palmi/
# Fichiers à root, en lecture seule pour le compte du service.
COPY apps/landing/serve.mjs /app/serve.mjs
# package.json : version du produit, lue par serve.mjs (`softwareVersion` des données structurées, #201).
COPY apps/landing/package.json /app/package.json
# palmi.css : jetons de la marque, partagés par la page et les pages juridiques ; palmi-logos.svg (dans *.svg) :
# logos des pages juridiques (issue #169).
COPY apps/landing/index.html apps/landing/palmi.css apps/landing/*.svg /app/public/
# Site multi-pages (issue #178) : pages produites par apps/landing/site/generer.mjs et engagées (aucune
# construction ici), feuille et script des pages intérieures, 404, plan du site, robots.txt, llms.txt.
COPY apps/landing/site.css apps/landing/site.js apps/landing/404.html apps/landing/sitemap.xml apps/landing/robots.txt apps/landing/llms.txt apps/landing/llms-full.txt /app/public/
# Fichier de clé IndexNow (#226) : `<clé>.txt`, nom tiré de site/indexnow.mjs (à garder identique).
COPY apps/landing/77d8d71246d20ced54e13e8bf8b89043.txt /app/public/
COPY apps/landing/fonctionnalites /app/public/fonctionnalites
COPY apps/landing/msp /app/public/msp
COPY apps/landing/securite /app/public/securite
COPY apps/landing/open-source /app/public/open-source
COPY apps/landing/hebergement /app/public/hebergement
COPY apps/landing/tarifs /app/public/tarifs
COPY apps/landing/faq /app/public/faq
COPY apps/landing/documentation /app/public/documentation
COPY apps/landing/plan-du-site /app/public/plan-du-site
COPY apps/landing/ecrans /app/public/ecrans
COPY apps/landing/vendor /app/public/vendor
# Version anglaise (/en/) et images de partage Open Graph / Twitter (issue #167).
COPY apps/landing/en /app/public/en
COPY apps/landing/partage /app/public/partage
# Pages juridiques (issues #142 à #146), en projet tant qu'elles portent le bandeau « Projet, non en vigueur ».
COPY apps/landing/juridique /app/public/juridique
# Signe des courriels de la console (#138), cité par https://rmm.pulsemyit.fr/email/rmm-hub.png dans les
# courriels déjà envoyés ; la console le sert désormais elle-même, à son URL de base.
COPY apps/landing/email /app/public/email
# Pages « Code ouvert » figées sur le commit déployé (étape licences), par-dessus les copies engagées.
COPY --from=licences /src/pages/ /app/public/
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/nodejs/bin/node", "/app/serve.mjs"]

# Essai de fumée (cible `smoke`, construite par .seve/workflows/main.yml avant la publication) : la page,
# le favicon, une image et chaque police de la page servis avec le bon type, et rien hors du dossier public.
FROM runtime AS smoke
COPY build/landing/smoke.mjs /tmp/smoke.mjs
RUN ["/nodejs/bin/node", "/tmp/smoke.mjs"]

# Image par défaut (dernière étape).
FROM runtime
