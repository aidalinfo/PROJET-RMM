#!/bin/sh
# Release (issue #257, avis de relecture) : le source annoncé doit être OBTENABLE par n'importe qui et correspondre au commit
# construit. Lancé par les workflows de release (tag `v*`) à côté de verifier-tag.sh, avant la construction, et par le
# contrôle de livraison (tools/release/verifier-livraison.sh) :
#
#   sh build/licences/verifier-source-distant.sh <dépôt https> <tag> <sha>     (depuis la racine du dépôt)
#
# Tout se fait SANS AUTHENTIFICATION : environnement vidé (aucun GH_TOKEN, GITHUB_TOKEN, identifiants CI, HOME vide),
# pas d'assistant d'identifiants git, pas de .netrc ni .curlrc. Étapes, chacune bloquante :
#   1. le tag existe sur le dépôt et pointe sur le commit construit (git ls-remote, tag annoté ou léger) ;
#   2. la page du commit répond ;
#   3. l'archive du tag est TÉLÉCHARGÉE (curl sans jeton), est une archive gzip/tar valide, et s'extrait ;
#   4. le commit inscrit par git dans l'archive (git get-tar-commit-id) est le commit construit ;
#   5. elle contient de quoi reconstruire (scripts de construction, verrous, Dockerfiles, workflows), la version de
#      Cargo.toml vaut celle du tag et son LICENSE est identique à celui qui est livré.
# Aucun succès par défaut : toute information manquante est un échec.
set -eu

[ "$#" -eq 3 ] || { echo "usage : verifier-source-distant.sh <dépôt https> <tag> <sha>" >&2; exit 2; }
repository=${1%/}
tag=$2
sha=$3
printf '%s' "$repository" | grep -Eq '^https://[A-Za-z0-9._~/%:@-]+$' \
  || { echo "dépôt du source absent ou invalide (https attendu) : '$1'" >&2; exit 1; }
printf '%s' "$sha" | grep -Eq '^[0-9a-f]{40}$' || { echo "SHA invalide : $sha" >&2; exit 1; }
printf '%s' "$tag" | grep -Eq '^v[0-9]+[.][0-9]+[.][0-9]+$' || { echo "tag de release invalide : $tag" >&2; exit 1; }
[ -s LICENSE ] || { echo "à lancer depuis la racine du dépôt (LICENSE introuvable)" >&2; exit 1; }
local_license=$(pwd)/LICENSE

# Environnement anonyme : rien d'autre que PATH ; HOME vide (ni ~/.netrc, ni ~/.curlrc, ni ~/.gitconfig).
anon_home=$(mktemp -d)
work=$(mktemp -d)
trap 'rm -rf "$anon_home" "$work"' EXIT INT TERM
anon() { env -i PATH="$PATH" HOME="$anon_home" GIT_TERMINAL_PROMPT=0 GIT_CONFIG_NOSYSTEM=1 "$@"; }

# 1. le tag, sur le dépôt, pointe sur le commit construit
refs=$(anon git -c credential.helper= ls-remote --tags "$repository" "refs/tags/$tag" "refs/tags/$tag^{}") \
  || { echo "dépôt $repository injoignable sans authentification (git ls-remote a échoué) : le source annoncé n'est pas obtenable par tous" >&2; exit 1; }
remote=$(printf '%s\n' "$refs" | awk -v t="refs/tags/$tag^{}" '$2 == t { print $1 }')
[ -n "$remote" ] || remote=$(printf '%s\n' "$refs" | awk -v t="refs/tags/$tag" '$2 == t { print $1 }')
[ -n "$remote" ] || { echo "le tag $tag n'existe pas sur $repository : le source annoncé est introuvable" >&2; exit 1; }
[ "$remote" = "$sha" ] \
  || { echo "le tag $tag pointe sur $remote sur $repository, pas sur le commit construit $sha" >&2; exit 1; }

# 2. la page du commit répond
anon curl -q -fsSIL --retry 3 --max-time 60 -o /dev/null "$repository/commit/$sha" \
  || { echo "la page du commit ne répond pas sans authentification : $repository/commit/$sha" >&2; exit 1; }

# 3. l'archive du tag : téléchargement réel, sans jeton
archive="$work/source.tar.gz"
anon curl -q -fsSL --retry 3 --max-time 600 -o "$archive" "$repository/archive/refs/tags/$tag.tar.gz" \
  || { echo "l'archive annoncée n'est pas téléchargeable sans authentification (404, dépôt privé ou erreur) : $repository/archive/refs/tags/$tag.tar.gz" >&2; exit 1; }
[ -s "$archive" ] || { echo "archive téléchargée vide" >&2; exit 1; }
gzip -t "$archive" 2>/dev/null || { echo "l'archive téléchargée n'est pas un gzip valide" >&2; exit 1; }
mkdir "$work/src"
tar -xzf "$archive" -C "$work/src" --strip-components=1 2>/dev/null \
  || { echo "l'archive téléchargée ne s'extrait pas" >&2; exit 1; }

# 4. le commit de l'archive est le commit construit
archived=$(gzip -dc "$archive" | anon git get-tar-commit-id 2>/dev/null) \
  || { echo "l'archive ne porte pas l'identifiant de son commit : impossible de prouver qu'elle correspond à $sha" >&2; exit 1; }
[ "$archived" = "$sha" ] \
  || { echo "l'archive du tag $tag est celle du commit $archived, pas du commit construit $sha" >&2; exit 1; }

# 5. de quoi reconstruire, au bon numéro de version, avec la même licence
for file in LICENSE NOTICE Cargo.toml Cargo.lock rust-toolchain.toml pnpm-lock.yaml pnpm-workspace.yaml package.json \
  build/licences/assembler.sh build/licences/source-lib.sh build/server/Dockerfile build/console/Dockerfile \
  build/landing/Dockerfile deploy/compose/caddy/Dockerfile build/agent-linux/Dockerfile build/agent-windows/Dockerfile \
  build/agent-macos/Dockerfile build/agent-android/Dockerfile .seve/workflows/images.yml .seve/workflows/main.yml \
  docs/exploitation/installation.md docs/exploitation/binaires-agent.md; do
  [ -s "$work/src/$file" ] || { echo "l'archive du tag $tag ne contient pas $file (nécessaire à la reconstruction)" >&2; exit 1; }
done
cmp -s "$work/src/LICENSE" "$local_license" || { echo "le LICENSE de l'archive diffère de celui qui est livré" >&2; exit 1; }
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$work/src/Cargo.toml" | head -n 1)
[ "v$version" = "$tag" ] || { echo "la version de Cargo.toml dans l'archive (v$version) ne correspond pas au tag $tag" >&2; exit 1; }

echo "source distant vérifié sans authentification : $repository, tag $tag -> $sha ; archive téléchargée, extraite, commit identique, éléments de reconstruction présents"
