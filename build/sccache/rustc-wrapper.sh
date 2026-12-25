#!/bin/sh
# RUSTC_WRAPPER posé par sccache-env.sh : `rustc-wrapper.sh <rustc> <arguments…>`, comme sccache.
# sccache seul fait échouer la compilation quand son serveur ne répond plus en cours de route (il en relance
# un, qui n'a pas les identifiants : ils sont retirés de l'environnement avant cargo). Ici, tout échec de
# sccache est rejoué par rustc lui-même : seul le verdict de rustc compte. Une vraie erreur de compilation
# s'affiche donc deux fois.
# RMM_SCCACHE_DOWN : témoin posé quand rustc réussit là où sccache a échoué ; la suite du RUN se passe alors
# de sccache, sans attendre à chaque crate un serveur absent.
set -u

[ ! -e "$RMM_SCCACHE_DOWN" ] || exec "$@"
sccache "$@" && exit 0
"$@" || exit $?
echo "sccache : en échec là où rustc réussit : suite de l'étape sans cache partagé" >&2
: > "$RMM_SCCACHE_DOWN" || true
exit 0
