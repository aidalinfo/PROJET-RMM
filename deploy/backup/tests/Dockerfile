# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Essai réel de la sauvegarde et de la restauration (issue #372, tests/reel.sh) sur le PostgreSQL de l'image
# du compose. AUCUN artefact. Contexte de construction : deploy.
#
#   docker buildx build -f deploy/backup/tests/Dockerfile --target check deploy
FROM postgres:17.12-trixie@sha256:97fb53376be3e4fb1a8a61421daa69dcc3bf2fa39bda3259f5245f9a455af1a9 AS essai
RUN apt-get update && apt-get install -y --no-install-recommends age openssh-client openssl \
  && rm -rf /var/lib/apt/lists/*
COPY backup/ /deploy/backup/
COPY compose/postgres/ /deploy/compose/postgres/
RUN sh /deploy/backup/tests/reel.sh && echo ok > /restauration-ok

FROM scratch AS check
COPY --from=essai /restauration-ok /
