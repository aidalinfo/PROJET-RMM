#!/bin/sh
# Signature Authenticode d'un rmm-agent.exe par Azure Artifact Signing (ADR 0032, issue #141), appelée
# par finalize.sh comme SIGN_COMMAND (chemin du binaire en dernier argument), dans l'image de
# construction, quand les trois secrets BuildKit sont présents et non vides :
#   <secrets>/azure_tenant_id      locataire Entra
#   <secrets>/azure_client_id      application `rmm-ci-signing` (rôle « Artifact Signing Certificate
#                                  Profile Signer » sur le compte, et rien d'autre)
#   <secrets>/azure_client_secret  son secret client
# Compte, profil, horodatage : signature-azure.conf (public).
#
# jsign (épinglé par le Dockerfile) obtient lui-même le jeton OAuth2 `client_credentials` : les trois
# valeurs lui sont passées en variables d'environnement AZURE_TENANT_ID / AZURE_CLIENT_ID /
# AZURE_CLIENT_SECRET, posées pour ce seul processus, jamais en argument (S11 : la ligne de commande est
# visible de tous les comptes). Sa sortie passe par un dossier temporaire 0700, effacé en sortie, et n'est
# affichée qu'après masquage des trois valeurs (une erreur Entra cite le locataire et le client).
#
# --replace : toute signature existante est remplacée (finalize.sh exige que le binaire change).
# Horodatage RFC 3161 obligatoire : le certificat d'Azure ne vit que quelques jours.
#
# Usage : [SIGNING_SECRETS_DIR=/run/secrets] [SIGNING_CONF=…/signature-azure.conf]
#         [JSIGN_JAR=/opt/jsign/jsign.jar] sign.sh <binaire>
set -eu

[ $# -ge 1 ] || { echo "usage : sign.sh <binaire>" >&2; exit 2; }
for binary do :; done
here=$(cd "$(dirname "$0")" && pwd)
secrets=${SIGNING_SECRETS_DIR:-/run/secrets}
conf=${SIGNING_CONF:-$here/signature-azure.conf}
jar=${JSIGN_JAR:-/opt/jsign/jsign.jar}

[ -f "$conf" ] || { echo "sign.sh : $conf absent" >&2; exit 1; }
# shellcheck source=/dev/null
. "$conf"
for name in azure_tenant_id azure_client_id azure_client_secret; do
  [ -s "$secrets/$name" ] || { echo "sign.sh : secret $name absent ou vide" >&2; exit 1; }
done
[ -f "$binary" ] || { echo "sign.sh : $binary absent" >&2; exit 1; }

umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM
# Valeurs sans fin de ligne (un secret déposé par `echo` en a une).
for name in azure_tenant_id azure_client_id azure_client_secret; do
  tr -d '\r\n' < "$secrets/$name" > "$work/$name"
done

# Masque les trois valeurs dans un journal (comparaison littérale, pas d'expression régulière).
mask() {
  awk -v t="$work/azure_tenant_id" -v c="$work/azure_client_id" -v s="$work/azure_client_secret" '
    BEGIN { getline vt < t; getline vc < c; getline vs < s; n = 0
            if (vs != "") v[++n] = vs; if (vc != "") v[++n] = vc; if (vt != "") v[++n] = vt }
    { line = $0
      for (i = 1; i <= n; i++) {
        out = ""; while ((p = index(line, v[i])) > 0) { out = out substr(line, 1, p - 1) "***"; line = substr(line, p + length(v[i])) }
        line = out line }
      print line }' "$1"
}

status=0
AZURE_TENANT_ID=$(cat "$work/azure_tenant_id") \
AZURE_CLIENT_ID=$(cat "$work/azure_client_id") \
AZURE_CLIENT_SECRET=$(cat "$work/azure_client_secret") \
  java -jar "$jar" \
    --storetype TRUSTEDSIGNING \
    --keystore "$SIGNING_ENDPOINT" \
    --alias "$SIGNING_ACCOUNT/$SIGNING_PROFILE" \
    --alg SHA-256 \
    --tsaurl "$SIGNING_TSA_URL" --tsmode RFC3161 --tsretries 3 --tsretrywait 10 \
    --replace \
    "$binary" > "$work/jsign.log" 2>&1 || status=$?
mask "$work/jsign.log"
if [ "$status" -ne 0 ]; then
  echo "sign.sh : jsign a échoué ($status) pour $binary (profil $SIGNING_ACCOUNT/$SIGNING_PROFILE)" >&2
  exit 1
fi
echo "signé par Azure Artifact Signing ($SIGNING_ACCOUNT/$SIGNING_PROFILE), horodaté par $SIGNING_TSA_URL"
