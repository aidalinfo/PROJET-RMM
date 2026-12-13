#!/bin/sh
# Depuis la racine du dépôt : produit le logo de courriel opaque à 144 px (@2x).
set -eu
pnpm dlx sharp-cli@5.2.0 -i brand/palmi-v0.2/logos/svg/PALMI_logo_couleur.svg -o apps/console/public/brand/palmi-logo-email.png -f png resize 144 -- flatten '#f8f7fd'
