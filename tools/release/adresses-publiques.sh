#!/bin/sh
# Adresses PUBLIQUES d'une release Sève d'agent (issue #203), sur le modèle de Pulse Chat : lues dans la
# sortie `public_url` de l'étape `seve/release` (`<serveur Sève>/public/r/<id du canal>/releases/<version>`),
# jamais écrites en dur. Aucune n'est un secret.
#
#   PUBLIC_URL=<steps.<id>.outputs.public_url> sh tools/release/adresses-publiques.sh <canal> <version>
#
# Échoue si la release n'est pas publique (`public: true` ne vaut qu'à la PREMIÈRE publication d'une
# version : une version déjà publiée en privé le reste) ou si son adresse n'est pas en https.
# Test : tools/releases-publiques.test.mjs.
set -eu

[ "$#" -eq 2 ] || { echo "usage : PUBLIC_URL=… adresses-publiques.sh <canal> <version>" >&2; exit 2; }
channel=$1
version=${2#v}
url=${PUBLIC_URL:-}

[ -n "$url" ] || {
  echo "Release publiée mais pas publique (déjà publiée en privé ?) : seve release visibility $channel $version --public" >&2
  exit 1
}
case "$url" in
  */releases/*) ;;
  *) echo "Adresse publique inattendue ($url) : <serveur>/public/r/<id>/releases/<version> attendu" >&2; exit 1 ;;
esac
base=${url%/releases/*}
case "$base" in
  https://*) ;;
  *) echo "Base publique hors https ($base) : SEVE_PUBLIC_URL du serveur Sève à vérifier" >&2; exit 1 ;;
esac

echo "Release publique ($channel $version) : $url"
echo "Base publique du canal $channel : $base"
