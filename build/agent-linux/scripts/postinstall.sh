#!/bin/sh
# Après installation ou mise à jour (deb : « configure » ; rpm : $1 = 1 installation, 2 mise à jour).
# Le service n'est PAS activé ici : « rmm-agent install » écrit la configuration puis l'active.
set -e
install -d -m 0700 -o root -g root /etc/rmm-agent /var/lib/rmm-agent
if [ -d /run/systemd/system ]; then
  systemctl daemon-reload || true
  # Mise à jour d'un agent en service : il redémarre sur le nouveau binaire.
  systemctl try-restart rmm-agent.service || true
fi
exit 0
