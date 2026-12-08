#!/bin/sh
# Remplit les secrets VIDES du fichier .env (ou du fichier donné) avec des valeurs aléatoires
# (openssl rand -hex 32 : 64 caractères hexadécimaux, sûrs dans une URL PostgreSQL). Une valeur déjà
# présente n'est jamais remplacée. Un secret ajouté par une version récente et ABSENT du fichier (mise à
# jour d'une installation existante, ex. RMM_DB_SERVER_PASSWORD, RMM_DB_CONSOLE_DATA_PASSWORD) est ajouté à la fin. Aucune valeur
# n'est affichée. Le fichier passe en 0600.
#
#   ./generate-secrets.sh [fichier .env]
set -eu

file=${1:-.env}
[ -f "$file" ] || { echo "$file introuvable : cp .env.example .env d'abord" >&2; exit 1; }
command -v openssl >/dev/null 2>&1 || { echo "openssl introuvable" >&2; exit 1; }

umask 077
tmp=$(mktemp "${file}.XXXXXX")
trap 'rm -f "$tmp"' EXIT

filled=""
while IFS= read -r line || [ -n "$line" ]; do
  case "$line" in
    POSTGRES_SUPERUSER_PASSWORD= | RMM_DB_PASSWORD= | RMM_DB_SERVER_PASSWORD= | RMM_DB_CONSOLE_DATA_PASSWORD= | BETTER_AUTH_SECRET= | RMM_SEED_PASSWORD=)
      name=${line%=}
      printf '%s=%s\n' "$name" "$(openssl rand -hex 32)" >> "$tmp"
      filled="$filled $name"
      ;;
    *)
      printf '%s\n' "$line" >> "$tmp"
      ;;
  esac
done < "$file"
# Secrets ajoutés depuis la création du fichier : seulement ceux qu'aucune ligne ne nomme.
for name in RMM_DB_SERVER_PASSWORD RMM_DB_CONSOLE_DATA_PASSWORD; do
  if ! grep -q "^$name=" "$file"; then
    printf '%s=%s\n' "$name" "$(openssl rand -hex 32)" >> "$tmp"
    filled="$filled $name"
  fi
done

chmod 600 "$tmp"
mv "$tmp" "$file"
trap - EXIT
if [ -n "$filled" ]; then
  echo "secrets générés dans $file :$filled"
else
  echo "aucun secret vide dans $file : rien changé"
fi
