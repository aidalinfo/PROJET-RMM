#!/bin/sh
# Avant suppression (deb : « remove », « purge » ; rpm : $1 = 0). Rien à faire lors d'une mise à jour
# (deb : « upgrade » ; rpm : $1 = 1).
set -e
case "$1" in
  remove|purge|0)
    if [ -d /run/systemd/system ]; then
      systemctl disable --now rmm-agent.service >/dev/null 2>&1 || true
    fi
    ;;
esac
exit 0
