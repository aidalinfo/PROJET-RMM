#!/bin/sh
# Installation manuelle de l'agent macOS NON notarisé (signé par le certificat interne, ADR 0017,
# ou non signé : Gatekeeper le bloque de la même façon s'il est en quarantaine).
# Doc : docs/exploitation/agent-macos.md.
#
#   sudo ./install.sh --server-url wss://rmm.example.com:8443/agent --pin <empreinte SHA-256> \
#                     --enrollment-token-file <fichier | ->
#
# Le jeton d'enrôlement se lit dans un fichier (ou sur l'entrée standard avec « - »), JAMAIS en
# argument : la ligne de commande d'un processus est visible de tous les comptes du poste.
#
# L'archive contient aussi, à sa racine, LICENSE, NOTICE, COPYRIGHT.txt, SOURCE.txt (code source correspondant)
# et THIRD-PARTY-NOTICES.txt (AGPL-3.0, issue #257) ; `rmm-agent install` les copie dans le dossier de l'agent.
#
# Ce script retire l'attribut de quarantaine du binaire de l'archive (posé si l'archive a été
# téléchargée par un navigateur), puis passe la main à « rmm-agent install », qui copie le binaire
# dans /Library/Application Support/rmm-agent/bin, écrit la configuration (0600, root) et charge le
# démon launchd fr.aidalinfo.rmm-agent.
set -eu

if [ "$(id -u)" -ne 0 ]; then
  echo "install.sh : à lancer avec sudo" >&2
  exit 1
fi
here=$(cd "$(dirname "$0")" && pwd)
binary="$here/rmm-agent"
if [ ! -f "$binary" ]; then
  echo "install.sh : $binary absent (lancer le script depuis l'archive décompressée)" >&2
  exit 1
fi
if xattr -p com.apple.quarantine "$binary" >/dev/null 2>&1; then
  echo "retrait de l'attribut de quarantaine de $binary (agent non notarisé)"
  xattr -d com.apple.quarantine "$binary"
fi
exec "$binary" install "$@"
