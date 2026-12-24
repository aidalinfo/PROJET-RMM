#!/bin/sh
# Faux pg_restore, lancé par faux-docker.sh avec la vraie commande du conteneur `db`. Comme le vrai, il ne lit
# que ce qu'il lui faut et s'arrête SANS vider son entrée : si le script ne la vide pas, age est interrompu.
set -eu
etat=${FAUX_ETAT:?FAUX_ETAT manquant}
entete=$(dd bs=1 count=5 2>/dev/null)
[ "$entete" = PGDMP ] || { echo "pg_restore: entrée invalide" >&2; exit 1; }
case "$*" in
  --list)
    printf ';\n; Selected TOC Entries:\n;\n7; 2615 16397 SCHEMA - rmm rmm_data\n'
    [ "${FAUX_SANS_AUTH:-0}" = 1 ] || printf '8; 2615 16386 SCHEMA - auth rmm\n'
    printf '223; 1259 16407 TABLE rmm machines rmm_data\n'
    [ -z "${FAUX_SOMMAIRE:-}" ] || cat "$FAUX_SOMMAIRE"
    ;;
  "--username=rmm_server "*" --schema=rmm" | "--username=rmm "*" --schema=auth --schema=public")
    [ -f "$etat/roles-poses" ] || { echo 'role "rmm_server" does not exist' >&2; exit 2; }
    touch "$etat/base-restauree"
    ;;
  *) echo "faux pg_restore : appel non prévu : $*" >&2; exit 99 ;;
esac
