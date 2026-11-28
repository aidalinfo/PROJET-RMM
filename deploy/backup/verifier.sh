#!/bin/sh
# Contrôle d'une sauvegarde SANS la restaurer (CDC §7.4, B2, B3). Sans docker.
#
#   ./verifier.sh /srv/sauvegardes-rmm/rmm-20261127T023000Z
#   ./verifier.sh --cle-publique-signature ~/rmm-sauvegarde-signature.pub \
#     --identite ~/rmm-sauvegarde.age.key /chemin/rmm-20261127T023000Z
#
#   --cle-publique-signature F     clé PUBLIQUE SSH de confiance (RMM_BACKUP_SIGNING_PUBKEY), gardée
#                                  hors de la sauvegarde : vérifie la signature du manifeste
#   --identite FICHIER             clé PRIVÉE age (base, dépôt de paquets et .env ; matériel aussi par
#                                  défaut)
#   --identite-materiel FICHIER    clé privée age du matériel cryptographique, si elle est distincte
#
# Avec la clé publique de signature : provenance (manifeste signé par le serveur). Sans elle, seule
# l'intégrité est contrôlée (le manifeste se recalcule : ce n'est pas une preuve de provenance).
# Sans clé age : manifeste et empreinte SHA-256 de chaque fichier chiffré. Avec clé, en plus : déchiffrement
# complet de chaque fichier (age authentifie : intégrité, pas provenance), en-tête du vidage pg_dump,
# variables attendues dans .env, contenu du matériel cryptographique (fichiers d'identité seuls, graine
# de 32 octets et certificat dont les empreintes sont celles du manifeste) et du dépôt de paquets (noms
# sha256/<empreinte> seuls, nombre égal au manifeste ; le contenu est comparé à l'empreinte à la
# restauration). Rien de déchiffré n'est écrit sur le disque
# ni affiché, hormis le certificat public, le temps de calculer son empreinte.
# Codes de sortie : 0 succès, 1 erreur d'exécution, 2 usage, 3 prérequis, 4 intégrité ou signature,
# 5 refus (clé privée donnée pour vérifier, clé publique lue dans la sauvegarde).
set -eu

here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=deploy/backup/lib.sh
. "$here/lib.sh"

usage() {
  sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'
  exit "$EXIT_USAGE"
}

identity=""
keys_identity=""
signing_pub=${RMM_BACKUP_SIGNING_PUBKEY:-}
backup=""
while [ $# -gt 0 ]; do
  case $1 in
    --identite) [ $# -ge 2 ] || usage; identity=$2; shift 2 ;;
    --identite-materiel) [ $# -ge 2 ] || usage; keys_identity=$2; shift 2 ;;
    --cle-publique-signature) [ $# -ge 2 ] || usage; signing_pub=$2; shift 2 ;;
    -h | --help) usage ;;
    -*) printf 'option inconnue : %s\n' "$1" >&2; usage ;;
    *) [ -z "$backup" ] || usage; backup=$1; shift ;;
  esac
done
[ -n "$backup" ] || usage

require_tool openssl

log "manifeste et empreintes : $backup"
if [ -n "$signing_pub" ]; then
  require_tool ssh-keygen "paquet openssh-client"
  verify_signature "$backup" "$signing_pub"
else
  warn "provenance NON vérifiée (--cle-publique-signature) : seule l'intégrité est contrôlée"
fi
verify_manifest "$backup"
manifest="$backup/$MANIFEST"
log "  créée le $(manifest_get "$manifest" cree_le)"
log "  certificat agents ($(manifest_get "$manifest" certificat_agents_source)) :" \
  "$(manifest_get "$manifest" certificat_agents_sha256)"

if [ -z "$identity" ] && [ -z "$keys_identity" ]; then
  log "contrôle sans clé réussi (aucun déchiffrement : --identite pour l'essai complet)"
  exit "$EXIT_OK"
fi

require_tool age "https://age-encryption.org"
require_tool tar
if [ -n "$identity" ]; then
  check_identity_file "$identity"
  log "déchiffrement d'essai : $DUMP_FILE"
  check_dump "$identity" "$backup/$DUMP_FILE"
  log "déchiffrement d'essai : $ENV_FILE"
  check_env "$identity" "$backup/$ENV_FILE"
  if [ "$(manifest_get "$manifest" format)" = "$BACKUP_FORMAT" ]; then
    log "déchiffrement d'essai : $PACKAGES_FILE"
    check_packages_archive "$identity" "$backup/$PACKAGES_FILE" "$manifest"
  fi
fi
[ -n "$keys_identity" ] || keys_identity=$identity
check_identity_file "$keys_identity"
log "déchiffrement d'essai : $KEYS_FILE"
check_keys_archive "$keys_identity" "$backup/$KEYS_FILE" "$manifest"
log "sauvegarde vérifiée : déchiffrable, complète, empreintes conformes au manifeste"
exit "$EXIT_OK"
