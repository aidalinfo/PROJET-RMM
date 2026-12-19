#!/bin/sh
# Contrôle de LIVRAISON d'une release (issue #257, avis de relecture) : prouve que les images publiées portent le source
# du tag, et que ce source est obtenable sans authentification. À lancer sur un poste avec docker, APRÈS la
# construction des images et AVANT d'annoncer la release (docs/exploitation/licences.md, checklist) :
#
#   sh tools/release/verifier-livraison.sh <tag> server=<image> console=<image> caddy=<image> landing=<image>
#
# Le RÔLE de chaque image est passé explicitement (jamais déduit de son nom) ; les quatre rôles sont exigés, une fois chacun.
# Pour chaque image : le dossier /usr/share/licenses/palmi/ (SOURCE.txt) annonce ce tag, le commit construit est celui du
# tag sur le dépôt (obtenu SANS authentification) et l'étiquette org.opencontainers.image.revision, quand elle existe, lui
# est égale. Rôle `console` : /app/source.json est EXIGÉ (copie réussie, non vide, JSON valide) et son dépôt, sa
# référence (refs/tags/<tag>) et son commit sont ceux du tag. Puis verifier-source-distant.sh (archive du tag).
# Aucun succès par défaut. Une image « NON CONFIGURÉ » (hors release) n'est PAS une offre de source : elle échoue.
set -eu

[ "$#" -eq 5 ] || { echo "usage : verifier-livraison.sh <tag> server=<image> console=<image> caddy=<image> landing=<image>" >&2; exit 2; }
tag=$1; shift
printf '%s' "$tag" | grep -Eq '^v[0-9]+[.][0-9]+[.][0-9]+$' || { echo "tag de release invalide : $tag" >&2; exit 1; }
[ -s Cargo.toml ] && [ -s LICENSE ] || { echo "à lancer depuis la racine du dépôt (au tag $tag)" >&2; exit 1; }
repository=$(sed -n 's/^repository = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
printf '%s' "$repository" | grep -Eq '^https://' || { echo "dépôt de Cargo.toml absent ou non https" >&2; exit 1; }

anon_home=$(mktemp -d)
work=$(mktemp -d)
trap 'rm -rf "$anon_home" "$work"' EXIT INT TERM
anon() { env -i PATH="$PATH" HOME="$anon_home" GIT_TERMINAL_PROMPT=0 GIT_CONFIG_NOSYSTEM=1 "$@"; }

refs=$(anon git -c credential.helper= ls-remote --tags "$repository" "refs/tags/$tag" "refs/tags/$tag^{}") \
  || { echo "dépôt $repository injoignable sans authentification" >&2; exit 1; }
sha=$(printf '%s\n' "$refs" | awk -v t="refs/tags/$tag^{}" '$2 == t { print $1 }')
[ -n "$sha" ] || sha=$(printf '%s\n' "$refs" | awk -v t="refs/tags/$tag" '$2 == t { print $1 }')
[ -n "$sha" ] || { echo "tag $tag introuvable sur $repository" >&2; exit 1; }
echo "tag $tag -> $sha sur $repository (sans authentification)"

# Rôles explicites : chacun des quatre, exactement une fois.
seen=
for pair in "$@"; do
  role=${pair%%=*}
  case "$pair" in *=?*) ;; *) echo "argument attendu role=image : '$pair'" >&2; exit 2 ;; esac
  case "$role" in server|console|caddy|landing) ;; *) echo "rôle inconnu : '$role' (server, console, caddy, landing)" >&2; exit 2 ;; esac
  case " $seen " in *" $role "*) echo "rôle en double : $role" >&2; exit 2 ;; esac
  seen="$seen $role"
done
for role in server console caddy landing; do
  case " $seen " in *" $role "*) ;; *) echo "rôle manquant : $role" >&2; exit 2 ;; esac
done

status=0
for pair in "$@"; do
  role=${pair%%=*}
  image=${pair#*=}
  name=$role
  id=$(docker create "$image") || { echo "$image : docker create impossible" >&2; status=1; continue; }
  if ! docker cp "$id:/usr/share/licenses/palmi/SOURCE.txt" "$work/$name.SOURCE.txt"; then
    echo "$image : SOURCE.txt absent de /usr/share/licenses/palmi/" >&2; status=1
    docker rm "$id" >/dev/null 2>&1 || true
    continue
  fi
  source_json_ok=1
  if [ "$role" = console ]; then
    source_json_ok=0
    if ! docker cp "$id:/app/source.json" "$work/$name.source.json" 2>/dev/null || [ ! -s "$work/$name.source.json" ]; then
      echo "$image (console) : /app/source.json absent, illisible ou vide (exigé)" >&2
    elif ! node -e '
      const [file, repo, ref, commit] = process.argv.slice(1)
      let j
      try { j = JSON.parse(require("fs").readFileSync(file, "utf8")) } catch (e) { console.error("JSON invalide : " + e.message); process.exit(1) }
      const wrong = [["repository", repo], ["ref", ref], ["commit", commit]].filter(([k, v]) => j[k] !== v)
      if (wrong.length) { console.error(wrong.map(([k, v]) => k + " = " + JSON.stringify(j[k]) + ", attendu " + JSON.stringify(v)).join(" ; ")); process.exit(1) }
    ' "$work/$name.source.json" "$repository" "refs/tags/$tag" "$sha"; then
      echo "$image (console) : /app/source.json ne correspond pas au tag $tag lu sur le dépôt" >&2
    else
      source_json_ok=1
    fi
  fi
  label=$(docker inspect --format '{{ index .Config.Labels "org.opencontainers.image.revision" }}' "$image" 2>/dev/null || true)
  docker rm "$id" >/dev/null 2>&1 || true
  source_txt=$work/$name.SOURCE.txt
  if grep -qiE 'NON CONFIGUR|NOT CONFIGURED' "$source_txt"; then echo "$image : SOURCE.txt « non configuré » : ce n'est pas une offre de source" >&2; status=1; continue; fi
  grep -qF "$repository/tree/$tag" "$source_txt" || { echo "$image : SOURCE.txt n'annonce pas $repository/tree/$tag" >&2; status=1; continue; }
  grep -qF "$sha" "$source_txt" || { echo "$image : le commit construit annoncé n'est pas $sha (commit du tag)" >&2; status=1; continue; }
  if [ -n "$label" ] && [ "$label" != "<no value>" ] && [ "$label" != "$sha" ]; then
    echo "$image : étiquette org.opencontainers.image.revision = $label, attendu $sha" >&2; status=1; continue
  fi
  [ "$source_json_ok" = 1 ] || { status=1; continue; }
  echo "$image : source du tag $tag, commit $sha"
done
[ "$status" = 0 ] || { echo "contrôle de livraison REFUSÉ" >&2; exit 1; }
sh build/licences/verifier-source-distant.sh "$repository" "$tag" "$sha"
echo "livraison vérifiée : images et source du tag $tag correspondent"
