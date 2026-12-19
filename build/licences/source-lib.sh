# Calcul du SOURCE annoncé d'un artefact (issue #257, AGPL §6) : sourcé par assembler.sh, et recopié octet pour
# octet dans deploy/compose/caddy/licences/ (le contexte de l'image Caddy ne voit pas build/ ; test d'égalité
# dans tools/licences/licences.test.mjs).
#
#   compute_source <version de Cargo.toml, vide = non vérifiée> <dépôt de Cargo.toml>
#
# Entrées d'environnement : GIT_COMMIT, SOURCE_REF, SOURCE_REPOSITORY (voir assembler.sh).
# Variables produites : release, tag, repository, commit, source_fr, source_en.
is_sha() { printf '%s' "$1" | grep -Eq '^[0-9a-f]{40}$'; }
is_https_url() { printf '%s' "$1" | grep -Eq '^https://[A-Za-z0-9._~/%:@-]+$'; }

compute_source() {
  version=$1
  cargo_repository=$2
  commit=${GIT_COMMIT:-}
  ref=${SOURCE_REF:-}
  override=${SOURCE_REPOSITORY:-}


  case "$ref" in
    refs/tags/v*)
      release=1
      tag=${ref#refs/tags/}
      if [ -n "$version" ]; then
        [ "$tag" = "v$version" ] \
          || { echo "construction de release : le tag $tag ne correspond pas à la version v$version de Cargo.toml" >&2; exit 1; }
      fi
      printf '%s' "$tag" | grep -Eq '^v[0-9]+[.][0-9]+[.][0-9]+$' \
        || { echo "construction de release : tag invalide ($tag), vX.Y.Z attendu" >&2; exit 1; }
      is_sha "$commit" \
        || { echo "construction de release : GIT_COMMIT doit être un SHA de 40 caractères hexadécimaux (reçu : '${commit}')" >&2; exit 1; }
      repository=$cargo_repository
      ;;
    *)
      release=0
      tag=
      if [ -n "$override" ]; then
        is_https_url "$override" || { echo "SOURCE_REPOSITORY invalide (https seulement, sans espace ni guillemet) : $override" >&2; exit 1; }
        repository=${override%/}
      else
        repository=
        echo "ATTENTION : construction hors release sans SOURCE_REPOSITORY : SOURCE.txt n'annoncera aucun dépôt (pas de repli vers l'amont)" >&2
      fi
      # `unknown` : valeur par défaut des ARG des Dockerfiles quand le workflow ne passe pas GIT_COMMIT.
      if [ "$commit" = unknown ]; then commit=; fi
      if [ -n "$commit" ]; then
        is_sha "$commit" || { echo "GIT_COMMIT n'est pas un SHA de 40 caractères hexadécimaux : $commit" >&2; exit 1; }
      else
        commit=unknown
      fi
      ;;
  esac

  if [ "$release" = 1 ]; then
    source_fr="  Source de la version : $repository/tree/$tag
    Archive du source    : $repository/archive/refs/tags/$tag.tar.gz
    Commit construit     : $commit"
    source_en="  Source of this version : $repository/tree/$tag
    Source archive         : $repository/archive/refs/tags/$tag.tar.gz
    Built commit           : $commit"
  elif [ -n "$repository" ] && [ "$commit" != unknown ]; then
    source_fr="  Source de ce commit : $repository/tree/$commit
    Archive du source   : $repository/archive/$commit.tar.gz
    Commit construit    : $commit
    (construction hors release : pas de tag de version pour cet artefact)"
    source_en="  Source of this commit : $repository/tree/$commit
    Source archive        : $repository/archive/$commit.tar.gz
    Built commit          : $commit
    (non-release build: no version tag for this artifact)"
  else
    source_fr="  Dépôt du source : NON CONFIGURÉ pour cette construction (aucun lien n'est annoncé).
    Commit construit : $commit
    Demandez le code source correspondant à la personne qui vous a remis cet artefact."
    source_en="  Source repository: NOT CONFIGURED for this build (no link is announced).
    Built commit: $commit
    Ask the person who gave you this artifact for the corresponding source code."
  fi
}

# Écrit SOURCE.txt : write_source_txt <sortie> <artefact> <version affichée> <doc de construction>
# (après compute_source).
write_source_txt() {
cat > "$1" <<TEXT
Code source correspondant / Corresponding source — $2 $3

FR — Ce logiciel est distribué sous licence GNU AGPL-3.0 (fichier LICENSE). Conformément à l'article 6 (d),
le code source correspondant à cette version est disponible gratuitement :

$source_fr

Construction : le fichier $4 de cette révision décrit la chaîne qui produit cet artefact, et
docs/exploitation/binaires-agent.md, docs/exploitation/installation.md de la même révision expliquent comment la
rejouer (les outils de construction y sont figés par version et empreinte).

EN — This software is distributed under the GNU AGPL-3.0 (LICENSE file). As required by section 6(d), the
complete corresponding source code for this version is available free of charge:

$source_en

Build instructions: $4 in that revision describes the toolchain that produces this artifact, and
docs/exploitation/binaires-agent.md and docs/exploitation/installation.md in the same revision explain how to
rebuild it (build tools are pinned by version and digest).
TEXT
}
