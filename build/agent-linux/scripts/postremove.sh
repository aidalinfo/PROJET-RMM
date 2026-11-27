#!/bin/sh
# Après suppression.
#   deb « remove » : binaire et unité retirés ; configuration et identité de l'agent GARDÉES ;
#   deb « purge »  : configuration, identité et cache supprimés ;
#   rpm $1 = 0     : suppression définitive (rpm n'a pas de purge) : tout est supprimé ;
#   mise à jour (deb « upgrade », rpm $1 = 1) : rien.
set -e
case "$1" in
  purge|0)
    rm -rf /etc/rmm-agent /var/lib/rmm-agent /var/cache/rmm-agent
    ;;
esac
if [ -d /run/systemd/system ]; then
  systemctl daemon-reload >/dev/null 2>&1 || true
fi
exit 0
