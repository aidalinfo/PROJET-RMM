#!/bin/sh
# Tests des scripts de sauvegarde, sans démon docker (faux-docker.sh) mais avec le VRAI age et le vrai
# openssl et le vrai ssh-keygen : sauvegarde, signature du manifeste (provenance), vérification,
# altérations, dépôt hors site compromis (configuration remplacée, manifeste recalculé), rotation,
# refus, et ordre de la restauration (matériel cryptographique en place avant tout démarrage de
# rmm-server).
#
#   sh deploy/backup/tests/run.sh
#
# Échoue (jamais ne se saute) si age, age-keygen, openssl ou ssh-keygen manquent.
# Noms de fichiers maîtrisés par le test : ls suffit.
# shellcheck disable=SC2012
set -eu

tests=$(cd "$(dirname "$0")" && pwd)
backup_dir=$(cd "$tests/.." && pwd)
for tool in age age-keygen openssl ssh-keygen tar sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || { echo "ÉCHEC : $tool introuvable" >&2; exit 1; }
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export RMM_DOCKER="$tests/faux-docker.sh"
chmod 755 "$RMM_DOCKER"
passed=0

fail() { echo "ÉCHEC : $*" >&2; exit 1; }
ok() { passed=$((passed + 1)); echo "ok $passed - $*"; }

# expect_code <code> <libellé> <commande…> : sortie dans $work/sortie.
expect_code() {
  want=$1
  label=$2
  shift 2
  set +e
  "$@" > "$work/sortie" 2>&1
  got=$?
  set -e
  if [ "$got" != "$want" ]; then
    cat "$work/sortie" >&2
    fail "$label : code $got, attendu $want"
  fi
  ok "$label"
}

fingerprint() { openssl x509 -in "$1" -outform DER | openssl dgst -sha256 -r | sed 's/ .*//'; }
key_hash() { openssl dgst -sha256 -r < "$1" | sed 's/ .*//'; }

# Clés age : une pour la base et .env, une autre pour le matériel cryptographique.
age-keygen -o "$work/donnees.key" 2>/dev/null
age-keygen -o "$work/materiel.key" 2>/dev/null
age-keygen -o "$work/autre.key" 2>/dev/null
age-keygen -y "$work/donnees.key" > "$work/donnees.pub"
age-keygen -y "$work/materiel.key" > "$work/materiel.pub"
# Signature du manifeste : clé privée sur le serveur, clé publique gardée par l'opérateur (ici, hors
# du répertoire des sauvegardes) ; une autre paire joue l'attaquant.
ssh-keygen -q -t ed25519 -N '' -C rmm-sauvegarde -f "$work/signature"
ssh-keygen -q -t ed25519 -N '' -C attaquant -f "$work/attaquant"

# Pile « en production » simulée : compose, .env, volume du serveur déjà initialisé, services en marche.
new_compose() {
  mkdir -p "$1"
  printf 'name: rmm\nservices:\n  db:\n    image: postgres:17-faux@sha256:00\n' \
    > "$1/docker-compose.yml"
}
new_compose "$work/prod"
cat > "$work/prod/.env" <<'EOF'
RMM_DOMAIN=example.test
RMM_SERVER_IMAGE=registre.example/rmm-server:1.4.2
POSTGRES_SUPERUSER_PASSWORD=secret-superutilisateur-de-test-0001
RMM_DB_PASSWORD=secret-base-de-test-0002
BETTER_AUTH_SECRET=secret-better-auth-de-test-0003
EOF
export FAUX_ETAT="$work/etat-prod"
mkdir -p "$FAUX_ETAT"
"$RMM_DOCKER" compose create
"$RMM_DOCKER" compose up -d
prod_volume="$FAUX_ETAT/volumes/rmm_server-data"
prod_fp=$(fingerprint "$prod_volume/agent-tls.crt")
prod_key=$(key_hash "$prod_volume/server-identity.key")

save() {
  sh "$backup_dir/sauvegarder.sh" --compose-dir "$work/prod" --destination "$work/sauvegardes" \
    --destinataires "$work/donnees.pub" --destinataires-materiel "$work/materiel.pub" \
    --cle-signature "$work/signature" "$@"
}

# --- Sauvegarde -----------------------------------------------------------------------------------------
expect_code 0 "sauvegarde complète" save --conserver 5
backup=$(ls -d "$work/sauvegardes"/rmm-*Z | tail -n 1)
manifest="$backup/manifeste.txt"
[ "$(sed -n 's/^certificat_agents_sha256=//p' "$manifest")" = "$prod_fp" ] \
  || fail "manifeste : empreinte du certificat"
[ "$(sed -n 's/^cle_identite_sha256=//p' "$manifest")" = "$prod_key" ] || fail "manifeste : clé"
grep -q '^certificat_agents_source=volume$' "$manifest" || fail "manifeste : source du certificat"
grep -q '^image=db faux/db:1 sha256:fauxdb$' "$manifest" || fail "manifeste : versions des images"
[ "$(grep -c '^fichier=' "$manifest")" = 3 ] || fail "manifeste : trois fichiers"
ok "manifeste : empreintes du certificat et de la clé, images, fichiers"
[ -s "$backup/manifeste.txt.sig" ] || fail "manifeste non signé"
grep -q 'BEGIN SSH SIGNATURE' "$backup/manifeste.txt.sig" || fail "signature SSH attendue"
ok "manifeste signé (manifeste.txt.sig)"
for secret in secret-superutilisateur secret-base secret-better-auth PGDMP; do
  ! grep -rq "$secret" "$backup" || fail "« $secret » en clair dans la sauvegarde"
  ! grep -q "$secret" "$work/sortie" || fail "« $secret » affiché par sauvegarder.sh"
done
! grep -q "$prod_key" "$work/sortie" || fail "empreinte de la clé affichée"
ok "aucun secret en clair dans la sauvegarde ni dans la sortie"
for f in "$work/sauvegardes"/.rmm-*.partiel; do [ ! -e "$f" ] || fail "répertoire partiel laissé"; done
ok "aucun répertoire partiel laissé"

# --- Vérification ---------------------------------------------------------------------------------------
expect_code 0 "vérification sans clé" sh "$backup_dir/verifier.sh" "$backup"
expect_code 0 "vérification avec les deux clés" sh "$backup_dir/verifier.sh" \
  --identite "$work/donnees.key" --identite-materiel "$work/materiel.key" "$backup"
expect_code 0 "signature valide acceptée" sh "$backup_dir/verifier.sh" \
  --cle-publique-signature "$work/signature.pub" "$backup"
grep -q 'signature du manifeste : valide' "$work/sortie" || fail "signature non annoncée valide"
expect_code 4 "signature d'une autre clé que celle de confiance : refusée" \
  sh "$backup_dir/verifier.sh" --cle-publique-signature "$work/attaquant.pub" "$backup"
expect_code 5 "clé PRIVÉE donnée pour vérifier : refusée" sh "$backup_dir/verifier.sh" \
  --cle-publique-signature "$work/signature" "$backup"
cp "$work/signature.pub" "$backup/confiance.pub"
expect_code 5 "clé publique lue DANS la sauvegarde : refusée" sh "$backup_dir/verifier.sh" \
  --cle-publique-signature "$backup/confiance.pub" "$backup"
rm "$backup/confiance.pub"
expect_code 4 "matériel chiffré pour une autre clé : refusé" sh "$backup_dir/verifier.sh" \
  --identite "$work/donnees.key" "$backup"
expect_code 4 "mauvaise clé : refusé" sh "$backup_dir/verifier.sh" --identite "$work/autre.key" \
  --identite-materiel "$work/materiel.key" "$backup"

altered() { rm -rf "$work/altere"; cp -R "$backup" "$work/altere"; }
altered
printf 'X' | dd of="$work/altere/base.dump.age" bs=1 seek=200 conv=notrunc 2>/dev/null
expect_code 4 "octet altéré : empreinte refusée" sh "$backup_dir/verifier.sh" "$work/altere"
altered
rm "$work/altere/configuration.env.age"
expect_code 4 "fichier manquant : refusé" sh "$backup_dir/verifier.sh" "$work/altere"
altered
sed -i 's/^format=.*/format=autre\/9/' "$work/altere/manifeste.txt"
expect_code 4 "format inconnu : refusé" sh "$backup_dir/verifier.sh" "$work/altere"
altered
sed -i "s/^certificat_agents_sha256=.*/certificat_agents_sha256=$(printf '%064d' 0)/" \
  "$work/altere/manifeste.txt"
expect_code 4 "empreinte du certificat différente : refusée au déchiffrement" \
  sh "$backup_dir/verifier.sh" --identite "$work/donnees.key" \
  --identite-materiel "$work/materiel.key" "$work/altere"
altered
sed -i 's/^fichier=\([0-9a-f]*\) base.dump.age/fichier=\1 ..\/base.dump.age/' \
  "$work/altere/manifeste.txt"
expect_code 4 "nom de fichier hors du répertoire : refusé" sh "$backup_dir/verifier.sh" "$work/altere"

# --- Provenance : dépôt hors site compromis ------------------------------------------------------------
# L'attaquant remplace configuration.env.age (image hostile), chiffrée vers la clé PUBLIQUE age (présente
# sur le serveur), et recalcule le manifeste : l'intégrité seule ne voit rien, la signature si.
forge() {
  rm -rf "$work/forgee"
  cp -R "$backup" "$work/forgee"
  rm "$work/forgee/configuration.env.age"
  sed 's#^RMM_SERVER_IMAGE=.*#RMM_SERVER_IMAGE=attaquant.example/rmm-server:piege#' "$work/prod/.env" \
    | age --encrypt -R "$work/donnees.pub" -o "$work/forgee/configuration.env.age"
  h=$(openssl dgst -sha256 -r < "$work/forgee/configuration.env.age" | sed 's/ .*//')
  sed -i "s/^fichier=[0-9a-f]* configuration.env.age$/fichier=$h configuration.env.age/" \
    "$work/forgee/manifeste.txt"
}
forge
expect_code 0 "manifeste recalculé : l'intégrité seule ne détecte rien (raison de la signature)" \
  sh "$backup_dir/verifier.sh" --identite "$work/donnees.key" --identite-materiel "$work/materiel.key" \
  "$work/forgee"
expect_code 4 "manifeste altéré : signature refusée" sh "$backup_dir/verifier.sh" \
  --cle-publique-signature "$work/signature.pub" "$work/forgee"
rm "$work/forgee/manifeste.txt.sig"
ssh-keygen -Y sign -f "$work/attaquant" -n rmm-sauvegarde "$work/forgee/manifeste.txt" 2>/dev/null
expect_code 4 "manifeste re-signé par l'attaquant : refusé" sh "$backup_dir/verifier.sh" \
  --cle-publique-signature "$work/signature.pub" "$work/forgee"

# --- Refus et échecs de la sauvegarde -------------------------------------------------------------------
expect_code 2 "sauvegarde sans clé de signature : usage" sh "$backup_dir/sauvegarder.sh" \
  --compose-dir "$work/prod" --destination "$work/sauvegardes" --destinataires "$work/donnees.pub"
expect_code 3 "clé PUBLIQUE donnée comme clé de signature : refusée" save \
  --cle-signature "$work/signature.pub"
cat "$work/donnees.key" > "$work/prive.pub"
expect_code 5 "clé PRIVÉE donnée comme destinataire : refusée" sh "$backup_dir/sauvegarder.sh" \
  --compose-dir "$work/prod" --destination "$work/sauvegardes" --destinataires "$work/prive.pub" \
  --cle-signature "$work/signature"
avant=$(ls "$work/sauvegardes" | wc -l)
export FAUX_PG_DUMP_ECHEC=1
expect_code 1 "pg_dump en échec : sauvegarde en échec" save
unset FAUX_PG_DUMP_ECHEC
[ "$(ls -A "$work/sauvegardes" | wc -l)" = "$avant" ] || fail "sauvegarde partielle laissée"
ok "rien n'est laissé après un échec de pg_dump"
expect_code 2 "option inconnue : usage" sh "$backup_dir/sauvegarder.sh" --nimporte
mkdir "$work/sauvegardes/a-garder"

# --- Rotation -------------------------------------------------------------------------------------------
sleep 1; save --conserver 2 > /dev/null
sleep 1; save --conserver 2 > /dev/null
[ "$(ls -d "$work/sauvegardes"/rmm-*Z | wc -l)" = 2 ] || fail "rotation : 2 sauvegardes attendues"
[ -d "$work/sauvegardes/a-garder" ] || fail "rotation : un répertoire étranger a été supprimé"
[ ! -d "$backup" ] || fail "rotation : la plus ancienne aurait dû partir"
ok "rotation : les 2 plus récentes gardées, rien d'autre touché"
backup=$(ls -d "$work/sauvegardes"/rmm-*Z | tail -n 1)

# --- Restauration complète sur une pile vierge ----------------------------------------------------------
restore() {
  sh "$backup_dir/restaurer.sh" --compose-dir "$1" --identite "$work/donnees.key" \
    --identite-materiel "$work/materiel.key" --cle-publique-signature "$work/signature.pub" \
    "${2:-$backup}"
}
new_compose "$work/vierge"
export FAUX_ETAT="$work/etat-vierge"
mkdir -p "$FAUX_ETAT"
expect_code 0 "restauration complète sur pile vierge" restore "$work/vierge"
cmp -s "$work/prod/.env" "$work/vierge/.env" || fail ".env restauré différent"
[ "$(stat -c %a "$work/vierge/.env")" = 600 ] || fail ".env restauré pas en 0600"
v="$FAUX_ETAT/volumes/rmm_server-data"
[ "$(fingerprint "$v/agent-tls.crt")" = "$prod_fp" ] || fail "certificat restauré différent"
[ "$(key_hash "$v/server-identity.key")" = "$prod_key" ] || fail "clé restaurée différente"
[ -f "$FAUX_ETAT/base-restauree" ] || fail "base non restaurée"
grep -q "$prod_fp" "$work/sortie" || fail "empreinte contrôlée non affichée"
grep -q 'signature du manifeste : valide' "$work/sortie" || fail "signature non vérifiée"
grep -q '^    RMM_SERVER_IMAGE=registre.example/rmm-server:1.4.2$' "$work/sortie" \
  || fail "images de la configuration restaurée non affichées"
ok ".env (0600), clé d'identité, certificat et base restaurés à l'identique ; images affichées"
journal="$FAUX_ETAT/journal"
line_of() { grep -n -- "$1" "$journal" | head -n 1 | cut -d: -f1; }
extract=$(line_of 'tar -C /data -xf')
[ -n "$extract" ] || fail "journal : extraction du matériel absente"
for later in 'compose up -d --wait db' 'compose up -d$' 'cert-fingerprint'; do
  l=$(line_of "$later")
  [ -n "$l" ] && [ "$l" -gt "$extract" ] || fail "journal : « $later » avant la restauration du matériel"
done
[ "$(line_of 'compose create')" -lt "$extract" ] || fail "journal : create après l'extraction"
[ "$(line_of 'pg_restore')" -lt "$(line_of 'compose up -d$')" ] || fail "base restaurée après up"
ok "ordre : create, matériel, base, démarrage, contrôle de l'empreinte"

expect_code 5 "pile non vierge (.env présent) : refus" restore "$work/vierge"

# Volume du serveur qui porte une AUTRE identité (rmm-server démarré trop tôt) : refus, rien écrasé.
new_compose "$work/premature"
export FAUX_ETAT="$work/etat-premature"
mkdir -p "$FAUX_ETAT"
"$RMM_DOCKER" compose create
"$RMM_DOCKER" compose up -d
rm "$FAUX_ETAT/cree" "$FAUX_ETAT"/en-marche-*
autre_key=$(key_hash "$FAUX_ETAT/volumes/rmm_server-data/server-identity.key")
expect_code 5 "volume du serveur avec une autre identité : refus" restore "$work/premature"
[ "$(key_hash "$FAUX_ETAT/volumes/rmm_server-data/server-identity.key")" = "$autre_key" ] \
  || fail "identité existante écrasée"
ok "l'identité existante n'est pas écrasée"

# Base déjà remplie : refus.
new_compose "$work/base-pleine"
export FAUX_ETAT="$work/etat-base-pleine"
mkdir -p "$FAUX_ETAT"
export FAUX_TABLES=12
expect_code 5 "base non vierge : refus" restore "$work/base-pleine"
unset FAUX_TABLES
[ ! -f "$FAUX_ETAT/base-restauree" ] || fail "base écrasée"

# Retour arrière d'une montée de version : volume du serveur conservé (même identité), base supprimée.
new_compose "$work/retour"
export FAUX_ETAT="$work/etat-retour"
mkdir -p "$FAUX_ETAT/volumes"
cp -R "$work/etat-prod/volumes/rmm_server-data" "$FAUX_ETAT/volumes/"
expect_code 0 "retour arrière : identité conservée, base restaurée" restore "$work/retour"
grep -q 'laissé tel quel' "$work/sortie" || fail "le matériel identique aurait dû être laissé"
! grep -q 'tar -C /data -xf' "$FAUX_ETAT/journal" || fail "matériel identique réécrit"
ok "matériel identique laissé tel quel"

# Provenance à la restauration : rien n'est touché tant que la signature n'est pas valide.
fresh() {
  new_compose "$work/$1"
  export FAUX_ETAT="$work/etat-$1"
  mkdir -p "$FAUX_ETAT"
}
fresh forgee-pile
forge
expect_code 4 "restauration d'une sauvegarde forgée : refusée" restore "$work/forgee-pile" "$work/forgee"
[ ! -e "$work/forgee-pile/.env" ] || fail "sauvegarde forgée : .env écrit"
[ ! -e "$FAUX_ETAT/journal" ] || fail "sauvegarde forgée : docker appelé"
ok "sauvegarde forgée : ni .env, ni docker"
rm "$work/forgee/manifeste.txt.sig"
expect_code 4 "signature absente : restauration refusée" restore "$work/forgee-pile" "$work/forgee"
rm -rf "$work/non-signee"
cp -R "$backup" "$work/non-signee"
rm "$work/non-signee/manifeste.txt.sig"
expect_code 4 "sauvegarde authentique mais non signée : refusée par défaut" \
  restore "$work/forgee-pile" "$work/non-signee"
expect_code 2 "restauration sans clé publique de signature ni --sans-signature : usage" \
  sh "$backup_dir/restaurer.sh" --compose-dir "$work/forgee-pile" --identite "$work/donnees.key" \
  --identite-materiel "$work/materiel.key" "$backup"
expect_code 0 "--sans-signature : sauvegarde non signée restaurée, avec avertissement" \
  sh "$backup_dir/restaurer.sh" --compose-dir "$work/forgee-pile" --identite "$work/donnees.key" \
  --identite-materiel "$work/materiel.key" --sans-signature "$work/non-signee"
grep -q 'provenance de la sauvegarde NON vérifiée' "$work/sortie" || fail "--sans-signature muet"
grep -q '^    RMM_SERVER_IMAGE=registre.example/rmm-server:1.4.2$' "$work/sortie" \
  || fail "--sans-signature : images non affichées"
ok "--sans-signature : avertissement et images affichées"

# --- Matériel seul (B2) ---------------------------------------------------------------------------------
new_compose "$work/essai"
export FAUX_ETAT="$work/etat-essai"
mkdir -p "$FAUX_ETAT"
export RMM_BACKUP_SIGNING_PUBKEY="$work/signature.pub"
expect_code 0 "essai isolé du matériel par le binaire du serveur" sh "$backup_dir/restaurer.sh" \
  --compose-dir "$work/essai" --materiel-seul --essai --identite "$work/materiel.key" "$backup"
grep -q 'cert-fingerprint' "$FAUX_ETAT/journal" || fail "cert-fingerprint non lancé"
[ -z "$(ls -A "$FAUX_ETAT/volumes")" ] || fail "volume d'essai non supprimé"
[ ! -e "$work/essai/.env" ] || fail "l'essai a écrit un .env"
ok "volume d'essai supprimé, pile intacte"
expect_code 4 "essai avec la mauvaise clé : refus" sh "$backup_dir/restaurer.sh" \
  --compose-dir "$work/essai" --materiel-seul --essai --identite "$work/donnees.key" "$backup"

cp "$work/prod/.env" "$work/essai/.env"
"$RMM_DOCKER" compose create
expect_code 0 "matériel seul dans la pile" sh "$backup_dir/restaurer.sh" --compose-dir "$work/essai" \
  --materiel-seul --identite "$work/materiel.key" "$backup"
[ "$(key_hash "$FAUX_ETAT/volumes/rmm_server-data/server-identity.key")" = "$prod_key" ] \
  || fail "matériel seul : clé différente"
touch "$FAUX_ETAT/en-marche-rmm-server"
expect_code 5 "matériel seul, rmm-server en marche : refus" sh "$backup_dir/restaurer.sh" \
  --compose-dir "$work/essai" --materiel-seul --identite "$work/materiel.key" "$backup"

echo "tous les tests passent ($passed)"
