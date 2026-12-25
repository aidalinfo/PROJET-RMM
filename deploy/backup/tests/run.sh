#!/bin/sh
# Tests des scripts de sauvegarde, sans démon docker (faux-docker.sh) mais avec le VRAI age et le vrai
# openssl et le vrai ssh-keygen : sauvegarde, signature du manifeste (provenance), vérification,
# altérations, dépôt hors site compromis (configuration remplacée, manifeste recalculé), rotation,
# refus, et ordre de la restauration (matériel cryptographique en place avant tout démarrage de
# rmm-server), dépôt de paquets dans sa propre archive (jamais dans le matériel), sauvegardes au format
# 1, migration d'une instance dont les paquets sont encore dans le volume du serveur.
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
  printf '%s\n' 'name: rmm' 'services:' '  db:' '    image: postgres:17-faux@sha256:00' \
    '  rmm-server:' '    volumes:' '      - server-data:/var/lib/rmm-server' \
    '      - packages-data:/var/lib/rmm-packages' > "$1/docker-compose.yml"
}
# Ajoute un fichier au dépôt de paquets d'un volume (nom = SHA-256 du contenu) ; affiche l'empreinte.
add_package() {
  mkdir -p "$1/sha256"
  printf '%s' "$2" > "$work/paquet.tmp"
  h=$(openssl dgst -sha256 -r < "$work/paquet.tmp" | sed 's/ .*//')
  mv "$work/paquet.tmp" "$1/sha256/$h"
  echo "$h"
}
# Membres d'une archive chiffrée, triés, sur une ligne.
members() { age --decrypt -i "$1" "$2" | tar -tf - | sed 's#^\./##' | sort | tr '\n' ' '; }
new_compose "$work/prod"
cat > "$work/prod/.env" <<'EOF'
RMM_DOMAIN=example.test
RMM_SERVER_IMAGE=registre.example/rmm-server:1.4.2
POSTGRES_SUPERUSER_PASSWORD=secret-superutilisateur-de-test-0001
RMM_DB_PASSWORD=secret-base-de-test-0002
RMM_DB_SERVER_PASSWORD=secret-serveur-de-test-0005
RMM_DB_CONSOLE_DATA_PASSWORD=secret-donnees-console-de-test-0006
BETTER_AUTH_SECRET=secret-better-auth-de-test-0003
EOF
export FAUX_ETAT="$work/etat-prod"
mkdir -p "$FAUX_ETAT"
"$RMM_DOCKER" compose create
"$RMM_DOCKER" compose up -d
prod_volume="$FAUX_ETAT/volumes/rmm_server-data"
prod_fp=$(fingerprint "$prod_volume/agent-tls.crt")
prod_key=$(key_hash "$prod_volume/server-identity.key")
# Dépôt de paquets en production : deux fichiers, et un envoi en cours dans tmp/ (jamais sauvegardé).
pkg_volume="$FAUX_ETAT/volumes/rmm_packages-data"
[ -d "$pkg_volume/sha256" ] && [ -d "$pkg_volume/tmp" ] || fail "faux docker : dépôt non créé au démarrage"
pkg1=$(add_package "$pkg_volume" "MSI-faux-premier-paquet")
pkg2=$(add_package "$pkg_volume" "EXE-faux-second-paquet")
echo envoi-en-cours > "$pkg_volume/tmp/0123456789abcdef"
# Fichier étranger dans le volume du serveur : il ne doit pas entrer dans l'archive du matériel.
echo notes > "$prod_volume/notes.txt"

save() {
  sh "$backup_dir/sauvegarder.sh" --compose-dir "$work/prod" --destination "$work/sauvegardes" \
    --destinataires "$work/donnees.pub" --destinataires-materiel "$work/materiel.pub" \
    --cle-signature "$work/signature" "$@"
}

# --- Sauvegarde -----------------------------------------------------------------------------------------
# Dépôt sans git (archive du commit) : version_depot doit valoir « inconnue », pas manquer.
GIT_DIR="$work/pas-de-git"
export GIT_DIR
expect_code 0 "sauvegarde complète" save --conserver 5
unset GIT_DIR
backup=$(ls -d "$work/sauvegardes"/rmm-*Z | tail -n 1)
manifest="$backup/manifeste.txt"
[ "$(sed -n 's/^certificat_agents_sha256=//p' "$manifest")" = "$prod_fp" ] \
  || fail "manifeste : empreinte du certificat"
[ "$(sed -n 's/^cle_identite_sha256=//p' "$manifest")" = "$prod_key" ] || fail "manifeste : clé"
grep -q '^certificat_agents_source=volume$' "$manifest" || fail "manifeste : source du certificat"
grep -q '^version_depot=inconnue$' "$manifest" || fail "manifeste : version_depot explicite hors git"
grep -q '^image=db faux/db:1 sha256:fauxdb$' "$manifest" || fail "manifeste : versions des images"
grep -q '^image=rmm-server faux/rmm-server:1 sha256:fauxrmm-server$' "$manifest" \
  || fail "manifeste : image de rmm-server"
[ "$(grep -c '^fichier=' "$manifest")" = 4 ] || fail "manifeste : quatre fichiers"
grep -q '^format=rmm-sauvegarde/2$' "$manifest" || fail "manifeste : format 2"
grep -q ' paquets.tar.age$' "$manifest" || fail "manifeste : paquets.tar.age non listé"
grep -q '^paquets_source=volume$' "$manifest" || fail "manifeste : source des paquets"
grep -q '^paquets_nombre=2$' "$manifest" || fail "manifeste : nombre de paquets"
ok "manifeste : empreintes du certificat et de la clé, images, quatre fichiers, paquets"
[ "$(members "$work/materiel.key" "$backup/materiel-crypto.tar.age")" = \
  "agent-tls.crt agent-tls.key server-identity.key " ] \
  || fail "matériel : $(members "$work/materiel.key" "$backup/materiel-crypto.tar.age")"
ok "archive du matériel : les trois fichiers d'identité, ni paquets, ni tmp/, ni fichier étranger"
expected_pkgs=$(printf '%s\n' "sha256/$pkg1" "sha256/$pkg2" | sort | tr '\n' ' ')
[ "$(members "$work/donnees.key" "$backup/paquets.tar.age")" = "$expected_pkgs" ] \
  || fail "paquets : $(members "$work/donnees.key" "$backup/paquets.tar.age")"
! age --decrypt -i "$work/materiel.key" "$backup/paquets.tar.age" > /dev/null 2>&1 \
  || fail "paquets chiffrés vers les destinataires du matériel"
ok "archive des paquets : sha256/<empreinte> seuls (sans tmp/), chiffrée vers les destinataires de la base"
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
# Déclaration au serveur (écran « Serveur » de la console) : nom du répertoire, nombre de paquets et
# taille, une fois la sauvegarde publiée.
declared=$(grep 'rmm-server record-backup' "$FAUX_ETAT/journal" | tail -n 1)
case $declared in
  *"--name ${backup##*/} --packages 2 --size-bytes "[0-9]*) ;;
  *) fail "déclaration au serveur : « $declared »" ;;
esac
grep -q 'sauvegarde déclarée au serveur' "$work/sortie" || fail "déclaration non annoncée"
ok "sauvegarde déclarée au serveur (record-backup : nom, paquets, taille)"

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
rm "$work/altere/paquets.tar.age"
expect_code 4 "archive des paquets manquante : refusée" sh "$backup_dir/verifier.sh" "$work/altere"
altered
sed -i '/^fichier=.* paquets.tar.age$/d' "$work/altere/manifeste.txt"
expect_code 4 "paquets.tar.age absent du manifeste (format 2) : refusé" \
  sh "$backup_dir/verifier.sh" "$work/altere"
altered
sed -i 's/^paquets_nombre=.*/paquets_nombre=3/' "$work/altere/manifeste.txt"
expect_code 4 "nombre de paquets différent du manifeste : refusé au déchiffrement" \
  sh "$backup_dir/verifier.sh" --identite "$work/donnees.key" \
  --identite-materiel "$work/materiel.key" "$work/altere"
# Archives re-fabriquées (chiffrées vers les clés publiques, manifeste recalculé et RE-SIGNÉ avec la
# vraie clé) : les contrôles de contenu, pas seulement la signature, doivent les refuser.
reseal() {
  h=$(openssl dgst -sha256 -r < "$1/$2" | sed 's/ .*//')
  sed -i "s/^fichier=[0-9a-f]* $2\$/fichier=$h $2/" "$1/manifeste.txt"
  rm -f "$1/manifeste.txt.sig"
  ssh-keygen -Y sign -f "$work/signature" -n rmm-sauvegarde "$1/manifeste.txt" 2>/dev/null
}
mkdir -p "$work/fab/sha256" "$work/fab/tmp"
printf 'MSI-faux-premier-paquet' > "$work/fab/sha256/$pkg1"
printf 'EXE-faux-second-paquet' > "$work/fab/sha256/$pkg2"
echo partiel > "$work/fab/tmp/0123456789abcdef"
altered
(cd "$work/fab" && tar -cf - sha256 tmp) | age --encrypt -R "$work/donnees.pub" \
  -o "$work/altere/paquets.tar.age.n"
mv "$work/altere/paquets.tar.age.n" "$work/altere/paquets.tar.age"
reseal "$work/altere" paquets.tar.age
expect_code 4 "archive des paquets avec tmp/ : refusée" sh "$backup_dir/verifier.sh" \
  --cle-publique-signature "$work/signature.pub" --identite "$work/donnees.key" \
  --identite-materiel "$work/materiel.key" "$work/altere"
grep -q 'membre inattendu' "$work/sortie" || fail "membre tmp/ non signalé"
altered
mkdir -p "$work/fab-materiel/packages/sha256"
cp "$prod_volume/server-identity.key" "$prod_volume/agent-tls.crt" "$prod_volume/agent-tls.key" \
  "$work/fab-materiel/"
cp "$work/fab/sha256/$pkg1" "$work/fab-materiel/packages/sha256/"
(cd "$work/fab-materiel" && tar -cf - server-identity.key agent-tls.crt agent-tls.key packages) \
  | age --encrypt -R "$work/materiel.pub" -o "$work/altere/materiel-crypto.tar.age.n"
mv "$work/altere/materiel-crypto.tar.age.n" "$work/altere/materiel-crypto.tar.age"
reseal "$work/altere" materiel-crypto.tar.age
expect_code 4 "format 2 : paquets dans l'archive du matériel, refusés" sh "$backup_dir/verifier.sh" \
  --cle-publique-signature "$work/signature.pub" --identite "$work/donnees.key" \
  --identite-materiel "$work/materiel.key" "$work/altere"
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
# Refus du serveur à la déclaration : la sauvegarde reste réussie, avec un avertissement.
export FAUX_RECORD_ECHEC=1
sleep 1
expect_code 0 "déclaration refusée par le serveur : sauvegarde quand même réussie" save --conserver 2
unset FAUX_RECORD_ECHEC
grep -q 'sauvegarde non déclarée au serveur' "$work/sortie" || fail "refus de déclaration non signalé"
[ "$(ls -d "$work/sauvegardes"/rmm-*Z | wc -l)" = 2 ] || fail "rotation : 2 sauvegardes attendues"
[ -d "$work/sauvegardes/a-garder" ] || fail "rotation : un répertoire étranger a été supprimé"
[ ! -d "$backup" ] || fail "rotation : la plus ancienne aurait dû partir"
ok "rotation : les 2 plus récentes gardées, rien d'autre touché"
backup=$(ls -d "$work/sauvegardes"/rmm-*Z | tail -n 1)

# --- Restauration complète sur une pile vierge ----------------------------------------------------------
# restore <pile> [<sauvegarde> [options…]]
restore() {
  _pile=$1
  shift
  _sauvegarde=$backup
  if [ $# -gt 0 ]; then
    _sauvegarde=$1
    shift
  fi
  sh "$backup_dir/restaurer.sh" --compose-dir "$_pile" --identite "$work/donnees.key" \
    --identite-materiel "$work/materiel.key" --cle-publique-signature "$work/signature.pub" \
    "$@" "$_sauvegarde"
}
new_compose "$work/vierge"
export FAUX_ETAT="$work/etat-vierge"
mkdir -p "$FAUX_ETAT"
expect_code 0 "restauration complète sur pile vierge" restore "$work/vierge"
cmp -s "$work/prod/.env" "$work/vierge/.env" || fail ".env restauré différent"
[ "$(stat -c %a "$work/vierge/.env")" = 600 ] || fail ".env restauré pas en 0600"
# Sans ce dossier, Compose refuse de lancer la CLI de secours console-admin (issue #79).
[ "$(stat -c %a "$work/vierge/amorcage")" = 700 ] || fail "amorcage/ non recréé en 0700"
grep -q 'AVANT le DNS' "$work/sortie" || fail "révocations à refaire avant le DNS non rappelées"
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
extract=$(line_of 'rmm_server-data:/data.*tar -C /data -xf')
[ -n "$extract" ] || fail "journal : extraction du matériel absente"
for later in 'compose up -d --wait db' 'compose up -d$' 'cert-fingerprint'; do
  l=$(line_of "$later")
  [ -n "$l" ] && [ "$l" -gt "$extract" ] || fail "journal : « $later » avant la restauration du matériel"
done
[ "$(line_of 'compose create')" -lt "$extract" ] || fail "journal : create après l'extraction"
[ "$(line_of 'pg_restore')" -lt "$(line_of 'compose up -d$')" ] || fail "base restaurée après up"
ok "ordre : create, matériel, base, démarrage, contrôle de l'empreinte"
# Issue #35 : sessions de la console purgées après la base, avant le démarrage.
[ -f "$FAUX_ETAT/sessions-purgees" ] || fail "sessions de la console non purgées"
purge=$(line_of 'delete from auth.session')
[ "$purge" -gt "$(line_of 'pg_restore')" ] && [ "$purge" -lt "$(line_of 'compose up -d$')" ] \
  || fail "journal : purge des sessions hors de l'ordre (après la base, avant le démarrage)"
ok "sessions de la console purgées après la base, avant le démarrage"
# Issue #301 : le vidage peut porter une vue ou une contrainte piégée. Le superutilisateur ne se connecte
# qu'une fois, avant la restauration, pour lire le catalogue ; la consigne finale ne le propose pas non plus.
super=$(grep -n -e '--username=postgres' -e '-U postgres' -e '--role' "$journal" || true)
[ "$(printf '%s\n' "$super" | grep -c .)" = 1 ] || fail "sessions superutilisateur inattendues : $super"
case $super in *"from pg_tables "*) ;; *) fail "le superutilisateur lit autre chose que le catalogue : $super" ;; esac
[ "${super%%:*}" -lt "$(line_of 'pg_restore')" ] || fail "session superutilisateur après la restauration"
grep -q '3 machine(s) inscrite(s)' "$work/sortie" || fail "machines restaurées non comptées"
! grep -q -e '-U postgres' -e '--username=postgres' "$work/sortie" \
  || fail "la consigne finale fait lire la base restaurée au superutilisateur"
grep -q -- '-U rmm_server -d rmm' "$work/sortie" || fail "consigne finale : suivi du parc sans le rôle rmm_server"
ok "aucune session superutilisateur sur la base restaurée, ni dans la consigne finale"
# Issue #368 : le schéma rmm est restauré par rmm_server, une fois les rôles posés et avant que auth existe.
previous=0
for step in 'pg_restore --list' 'run --rm --no-deps -T db-roles' 'pg_restore --username=rmm_server .*--schema=rmm$' \
  'revoke all on schema rmm' 'create schema auth' 'pg_restore --username=rmm .*--schema=auth --schema=public$' 'delete from auth.session'; do
  l=$(line_of "$step")
  [ -n "$l" ] && [ "$l" -gt "$previous" ] || fail "journal : « $step » absent ou hors de l'ordre"
  previous=$l
done
[ "$(grep -c 'pg_restore --username' "$journal")" = 2 ] || fail "restauration : pg_restore inattendu"
ok "schéma rmm restauré par rmm_server avant auth, comptes restaurés ensuite par rmm, malgré un pg_restore qui ferme son entrée tôt"
# Code dans public ou auth : refus avant de toucher à la base. Tables dans public (console antérieure au schéma auth) :
# restaurées. Schéma étranger : signalé, non restauré.
new_compose "$work/public-code"
export FAUX_ETAT="$work/etat-public-code" FAUX_SOMMAIRE="$work/sommaire"
mkdir -p "$FAUX_ETAT"
printf '%s\n' '230; 1259 16500 TABLE public user rmm' '231; 1255 16501 FUNCTION public porte() rmm' \
  '232; 1259 16502 TABLE auth session rmm' '233; 2620 16503 TRIGGER auth session vol rmm' > "$FAUX_SOMMAIRE"
expect_code 5 "code dans les schémas public et auth du vidage" restore "$work/public-code"
grep -q 'FUNCTION public porte()' "$work/sortie" || fail "refus sans nommer l'objet de public"
grep -q 'TRIGGER auth session vol' "$work/sortie" || fail "refus sans nommer l'objet de auth"
! grep -q 'TABLE' "$work/sortie" || fail "une table de public ou auth est refusée"
[ ! -f "$FAUX_ETAT/base-restauree" ] && [ ! -f "$FAUX_ETAT/en-marche-rmm-server" ] \
  || fail "base restaurée ou pile démarrée malgré le refus"
new_compose "$work/public-tables"
export FAUX_ETAT="$work/etat-public-tables" FAUX_SANS_AUTH=1
mkdir -p "$FAUX_ETAT"
printf '%s\n' '9; 2615 16500 SCHEMA - autre rmm' '230; 1259 16501 TABLE public user rmm' \
  '3432; 0 16501 TABLE DATA public user rmm' '3300; 2606 16502 CONSTRAINT public user user_pkey rmm' > "$FAUX_SOMMAIRE"
expect_code 0 "vidage antérieur au schéma auth, tables dans public" restore "$work/public-tables"
grep -q 'NON restauré(s) : autre' "$work/sortie" || fail "schéma étranger non signalé"
[ ! -f "$FAUX_ETAT/auth-cree" ] || fail "schéma auth créé pour un vidage qui n'en a pas"
unset FAUX_SOMMAIRE FAUX_SANS_AUTH
export FAUX_ETAT="$work/etat-vierge"
ok "public et auth : code refusé avant toute restauration, tables acceptées ; schéma étranger signalé"
vp="$FAUX_ETAT/volumes/rmm_packages-data"
[ "$(cat "$vp/sha256/$pkg1")" = MSI-faux-premier-paquet ] || fail "paquet 1 non restauré"
[ "$(cat "$vp/sha256/$pkg2")" = EXE-faux-second-paquet ] || fail "paquet 2 non restauré"
[ ! -e "$vp/tmp/0123456789abcdef" ] || fail "envoi en cours (tmp/) restauré"
[ ! -e "$v/packages" ] && [ ! -e "$v/notes.txt" ] || fail "volume du serveur : autre chose que l'identité"
grep -q '2 fichier(s), chacun conforme à son empreinte' "$work/sortie" || fail "contrôle des paquets muet"
pkg_line=$(line_of 'rmm_packages-data:/data.*tar -C /data -xf -')
[ -n "$pkg_line" ] || fail "journal : extraction des paquets absente"
# (la commande du conteneur tient sur plusieurs lignes du journal)
sed -n "${pkg_line},\$p" "$journal" | head -n 8 | grep -q sha256sum \
  || fail "journal : paquets non comparés à leur empreinte"
[ "$pkg_line" -gt "$extract" ] && [ "$pkg_line" -lt "$(line_of 'compose up -d --wait db')" ] \
  || fail "journal : paquets restaurés hors de l'ordre (après le matériel, avant la base)"
ok "dépôt de paquets restauré dans packages-data (sans tmp/), contrôlé, avant tout démarrage"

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

# Paquet dont le contenu ne correspond plus à son nom : sauvegarde re-fabriquée et re-signée avec la
# vraie clé (manifeste cohérent) ; seul le contrôle d'empreinte dans le volume la refuse.
new_compose "$work/paquet-altere"
export FAUX_ETAT="$work/etat-paquet-altere"
mkdir -p "$FAUX_ETAT"
rm -rf "$work/paquet-altere-sauv"
cp -R "$backup" "$work/paquet-altere-sauv"
printf 'contenu-remplace' > "$work/fab/sha256/$pkg1"
(cd "$work/fab" && tar -cf - sha256) | age --encrypt -R "$work/donnees.pub" \
  -o "$work/paquet-altere-sauv/paquets.tar.age"
reseal "$work/paquet-altere-sauv" paquets.tar.age
expect_code 4 "paquet au contenu différent de son empreinte : restauration refusée" \
  restore "$work/paquet-altere" "$work/paquet-altere-sauv"
grep -q "empreinte différente : $pkg1" "$work/sortie" || fail "paquet altéré non nommé"
! grep -q 'compose up -d$' "$FAUX_ETAT/journal" || fail "pile démarrée malgré un paquet altéré"
ok "paquet altéré : nommé, pile non démarrée"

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
! grep -q 'rmm_server-data:/data.*tar -C /data -xf' "$FAUX_ETAT/journal" \
  || fail "matériel identique réécrit"
ok "matériel identique laissé tel quel"
[ -f "$FAUX_ETAT/volumes/rmm_packages-data/sha256/$pkg1" ] || fail "retour arrière : paquets non restaurés"

# --- Sauvegarde au format 1 (paquets DANS l'archive du matériel) ----------------------------------------
# Fabriquée depuis une sauvegarde au format 2 : matériel avec packages/sha256 et packages/tmp, sans
# paquets.tar.age, manifeste au format 1 signé par la vraie clé. Elle reste vérifiable et restaurable ;
# ses paquets vont dans packages-data, jamais dans le volume du serveur.
rm -rf "$work/v1" "$work/fab-v1"
cp -R "$backup" "$work/v1"
mkdir -p "$work/fab-v1/packages/sha256" "$work/fab-v1/packages/tmp"
cp "$prod_volume/server-identity.key" "$prod_volume/agent-tls.crt" "$prod_volume/agent-tls.key" \
  "$work/fab-v1/"
cp "$pkg_volume/sha256/$pkg1" "$pkg_volume/sha256/$pkg2" "$work/fab-v1/packages/sha256/"
echo partiel > "$work/fab-v1/packages/tmp/0123456789abcdef"
(cd "$work/fab-v1" && tar -cf - server-identity.key agent-tls.crt agent-tls.key packages) | age --encrypt -R "$work/materiel.pub" \
  -o "$work/v1/materiel-crypto.tar.age"
rm "$work/v1/paquets.tar.age"
sed -i -e 's/^format=.*/format=rmm-sauvegarde\/1/' -e '/^paquets_/d' -e '/ paquets.tar.age$/d' \
  "$work/v1/manifeste.txt"
reseal "$work/v1" materiel-crypto.tar.age
expect_code 0 "format 1 : vérifiable avec les deux clés" sh "$backup_dir/verifier.sh" \
  --cle-publique-signature "$work/signature.pub" --identite "$work/donnees.key" \
  --identite-materiel "$work/materiel.key" "$work/v1"
grep -q 'format 1' "$work/sortie" || fail "format 1 non signalé"
fresh_v1() { new_compose "$work/$1"; export FAUX_ETAT="$work/etat-$1"; mkdir -p "$FAUX_ETAT"; }
fresh_v1 pile-v1
expect_code 0 "format 1 : restauration complète sur pile vierge" restore "$work/pile-v1" "$work/v1"
v1s="$FAUX_ETAT/volumes/rmm_server-data"
v1p="$FAUX_ETAT/volumes/rmm_packages-data"
[ "$(key_hash "$v1s/server-identity.key")" = "$prod_key" ] || fail "format 1 : clé différente"
[ ! -e "$v1s/packages" ] || fail "format 1 : paquets laissés dans le volume du serveur"
[ -f "$v1p/sha256/$pkg1" ] && [ -f "$v1p/sha256/$pkg2" ] || fail "format 1 : paquets non restaurés"
[ ! -e "$v1p/tmp/0123456789abcdef" ] || fail "format 1 : tmp/ restauré"
ok "format 1 : identité dans server-data, paquets dans packages-data, sans tmp/"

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
unsigned() {
  sh "$backup_dir/restaurer.sh" --compose-dir "$work/forgee-pile" --identite "$work/donnees.key" \
    --identite-materiel "$work/materiel.key" --sans-signature "$@" "$work/non-signee"
}
# Issue #34 : sans signature, arrêt après l'affichage des images, rien d'écrit ni de lancé.
expect_code 5 "--sans-signature : arrêt après l'affichage des images" unsigned
grep -q 'provenance de la sauvegarde NON vérifiée' "$work/sortie" || fail "--sans-signature muet"
grep -q '^    RMM_SERVER_IMAGE=registre.example/rmm-server:1.4.2$' "$work/sortie" \
  || fail "--sans-signature : images non affichées"
[ ! -e "$work/forgee-pile/.env" ] || fail "--sans-signature non confirmé : .env écrit"
! grep -q 'compose create' "$FAUX_ETAT/journal" 2>/dev/null || fail "--sans-signature non confirmé : pile créée"
digest=$(sed -n 's/.*--confirmer-images \([0-9a-f]\{16\}\).*/\1/p' "$work/sortie" | head -n 1)
[ -n "$digest" ] || fail "--sans-signature : empreinte des images non donnée"
ok "--sans-signature : avertissement, images affichées, arrêt sans rien écrire"
expect_code 5 "--sans-signature, empreinte d'autres images : refus" unsigned --confirmer-images 0123456789abcdef
[ ! -e "$work/forgee-pile/.env" ] || fail "--sans-signature, mauvaise empreinte : .env écrit"
expect_code 0 "--sans-signature, images confirmées : sauvegarde non signée restaurée" \
  unsigned --confirmer-images "$digest"
expect_code 2 "--confirmer-images sans --sans-signature : usage" \
  restore "$work/forgee-pile" "$backup" --confirmer-images "$digest"

# Issue #22 : configuration antérieure aux rôles rmm_server et rmm_console_data : mots de passe ajoutés.
fresh ancienne-conf-pile
rm -rf "$work/ancienne-conf"
cp -R "$backup" "$work/ancienne-conf"
grep -v '^RMM_DB_SERVER_PASSWORD=\|^RMM_DB_CONSOLE_DATA_PASSWORD=' "$work/prod/.env" \
  | age --encrypt -R "$work/donnees.pub" -o "$work/ancienne-conf/configuration.env.age"
reseal "$work/ancienne-conf" configuration.env.age
expect_code 0 "configuration sans RMM_DB_SERVER_PASSWORD : restaurée" \
  restore "$work/ancienne-conf-pile" "$work/ancienne-conf"
for name in RMM_DB_SERVER_PASSWORD RMM_DB_CONSOLE_DATA_PASSWORD; do
  grep -Eq "^$name=[0-9a-f]{64}\$" "$work/ancienne-conf-pile/.env" \
    || fail "$name non ajouté à la configuration restaurée"
  [ "$(grep -c "^$name=" "$work/ancienne-conf-pile/.env")" = 1 ] || fail "$name ajouté deux fois"
done
ok "configuration antérieure aux rôles rmm_server et rmm_console_data : mots de passe ajoutés"

# Issue #34 : une configuration qui définit COMPOSE_* est refusée, même signée.
fresh compose-pile
rm -rf "$work/compose-var"
cp -R "$backup" "$work/compose-var"
{ cat "$work/prod/.env"; echo 'COMPOSE_FILE=/tmp/autre-compose.yml'; } \
  | age --encrypt -R "$work/donnees.pub" -o "$work/compose-var/configuration.env.age"
reseal "$work/compose-var" configuration.env.age
expect_code 5 "configuration signée avec COMPOSE_FILE : refusée" restore "$work/compose-pile" "$work/compose-var"
[ ! -e "$work/compose-pile/.env" ] || fail "COMPOSE_* : .env écrit"
ok "COMPOSE_* refusé avant toute écriture"

# Issue #35 : fraîcheur. Répertoire au nom récent mais manifeste (signé) ancien : refus ; sauvegarde
# ancienne sous son vrai nom : refus au-delà de --age-max, acceptée si l'exploitant le demande.
resign() {
  rm -f "$1/manifeste.txt.sig"
  ssh-keygen -Y sign -f "$work/signature" -n rmm-sauvegarde "$1/manifeste.txt" 2>/dev/null
}
fresh vieille-pile
rm -rf "$work/sauvegardes-test"
mkdir -p "$work/sauvegardes-test"
substituee="$work/sauvegardes-test/${backup##*/}"
cp -R "$backup" "$substituee"
sed -i 's/^cree_le=.*/cree_le=2020-01-01T00:00:05Z/' "$substituee/manifeste.txt"
resign "$substituee"
expect_code 4 "sauvegarde ancienne dans un répertoire au nom récent : refusée" \
  restore "$work/vieille-pile" "$substituee"
grep -q 'ne correspond pas à la date signée' "$work/sortie" || fail "substitution non signalée"
vieille="$work/sauvegardes-test/rmm-20200101T000000Z"
mv "$substituee" "$vieille"
expect_code 5 "sauvegarde de plus de 30 jours : refusée par défaut" restore "$work/vieille-pile" "$vieille"
grep -q 'au-delà de --age-max 30' "$work/sortie" || fail "âge non signalé"
[ ! -e "$work/vieille-pile/.env" ] || fail "sauvegarde ancienne : .env écrit"
expect_code 0 "sauvegarde ancienne avec --age-max explicite : restaurée" \
  restore "$work/vieille-pile" "$vieille" --age-max 100000
ok "fraîcheur : nom du répertoire et âge contrôlés contre la date signée"

# --- Matériel seul (B2) ---------------------------------------------------------------------------------
new_compose "$work/essai"
export FAUX_ETAT="$work/etat-essai"
mkdir -p "$FAUX_ETAT"
export RMM_BACKUP_SIGNING_PUBKEY="$work/signature.pub"
expect_code 0 "essai isolé du matériel par le binaire du serveur" sh "$backup_dir/restaurer.sh" \
  --compose-dir "$work/essai" --materiel-seul --essai --identite "$work/materiel.key" "$backup"
grep -q 'cert-fingerprint' "$FAUX_ETAT/journal" || fail "cert-fingerprint non lancé"
! grep -q 'packages' "$FAUX_ETAT/journal" || fail "essai du matériel : dépôt de paquets touché"
[ -z "$(ls -A "$FAUX_ETAT/volumes")" ] || fail "volume d'essai non supprimé"
[ ! -e "$work/essai/.env" ] || fail "l'essai a écrit un .env"
ok "volume d'essai supprimé, pile intacte"
expect_code 4 "essai avec la mauvaise clé : refus" sh "$backup_dir/restaurer.sh" \
  --compose-dir "$work/essai" --materiel-seul --essai --identite "$work/donnees.key" "$backup"

# Image de l'essai : par défaut celle du manifeste signé (images de la CI, sans rmm-server:local).
trial() {
  sh "$backup_dir/restaurer.sh" --compose-dir "$work/essai" --materiel-seul --essai \
    --identite "$work/materiel.key" "$@"
}
trial_image() { grep 'cert-fingerprint' "$FAUX_ETAT/journal" | tail -n 1 | awk '{ print $(NF - 1) }'; }
export FAUX_IMAGES="faux/rmm-server:1"
expect_code 0 "essai sans --image-serveur : image rmm-server du manifeste" trial "$backup"
[ "$(trial_image)" = faux/rmm-server:1 ] || fail "essai : image $(trial_image), attendu celle du manifeste"
export FAUX_IMAGES="sha256:fauxrmm-server"
expect_code 0 "essai : image du manifeste chargée sous une autre étiquette (identifiant)" trial "$backup"
[ "$(trial_image)" = sha256:fauxrmm-server ] || fail "essai : identifiant du manifeste non utilisé"
export FAUX_IMAGES="rmm-server:local"
expect_code 0 "essai : repli sur rmm-server:local si l'image du manifeste est absente" trial "$backup"
[ "$(trial_image)" = rmm-server:local ] || fail "essai : repli rmm-server:local"
export FAUX_IMAGES=""
expect_code 3 "essai : aucune image présente, refus qui nomme l'image du manifeste" trial "$backup"
grep -q 'faux/rmm-server:1' "$work/sortie" || fail "essai : message sans l'image du manifeste"
export FAUX_IMAGES="faux/rmm-server:1"
expect_code 3 "essai : --image-serveur absent de l'hôte, sans repli" trial --image-serveur autre:9 "$backup"
rm -rf "$work/sans-image"
cp -R "$backup" "$work/sans-image"
sed -i '/^image=rmm-server /d' "$work/sans-image/manifeste.txt"
rm -f "$work/sans-image/manifeste.txt.sig"
ssh-keygen -Y sign -f "$work/signature" -n rmm-sauvegarde "$work/sans-image/manifeste.txt" 2>/dev/null
export FAUX_IMAGES=""
expect_code 3 "essai : manifeste sans image rmm-server, message clair" trial "$work/sans-image"
grep -q "aucune image rmm-server" "$work/sortie" || fail "essai : message sans image au manifeste"
unset FAUX_IMAGES
ok "image de l'essai : manifeste, identifiant, replis et refus nommés"

cp "$work/prod/.env" "$work/essai/.env"
"$RMM_DOCKER" compose create
expect_code 0 "matériel seul dans la pile" sh "$backup_dir/restaurer.sh" --compose-dir "$work/essai" \
  --materiel-seul --identite "$work/materiel.key" "$backup"
[ "$(key_hash "$FAUX_ETAT/volumes/rmm_server-data/server-identity.key")" = "$prod_key" ] \
  || fail "matériel seul : clé différente"
[ -z "$(ls -A "$FAUX_ETAT/volumes/rmm_packages-data")" ] || fail "matériel seul : paquets écrits"
! grep -q 'rmm_packages-data' "$FAUX_ETAT/journal" || fail "matériel seul : dépôt de paquets touché"
ok "matériel seul : ni le volume ni l'archive des paquets ne sont touchés"
touch "$FAUX_ETAT/en-marche-rmm-server"
expect_code 5 "matériel seul, rmm-server en marche : refus" sh "$backup_dir/restaurer.sh" \
  --compose-dir "$work/essai" --materiel-seul --identite "$work/materiel.key" "$backup"

# --- Instance existante : paquets encore dans le volume du serveur ---------------------------------------
# Pile d'avant le volume packages-data : paquets sous packages/ de server-data, avec un tmp/.
legacy_stack() {
  new_compose "$work/$1"
  cp "$work/prod/.env" "$work/$1/.env"
  export FAUX_ETAT="$work/etat-$1"
  mkdir -p "$FAUX_ETAT/volumes"
  cp -R "$work/etat-prod/volumes/rmm_server-data" "$FAUX_ETAT/volumes/"
  rm -f "$FAUX_ETAT/volumes/rmm_server-data/notes.txt"
  mkdir -p "$FAUX_ETAT/volumes/rmm_server-data/packages/sha256" \
    "$FAUX_ETAT/volumes/rmm_server-data/packages/tmp"
  cp "$pkg_volume/sha256/$pkg1" "$FAUX_ETAT/volumes/rmm_server-data/packages/sha256/"
  echo partiel > "$FAUX_ETAT/volumes/rmm_server-data/packages/tmp/0123456789abcdef"
  touch "$FAUX_ETAT/cree" "$FAUX_ETAT/en-marche-db"
}
save_from() {
  sh "$backup_dir/sauvegarder.sh" --compose-dir "$work/$1" --destination "$work/sauv-$1" \
    --destinataires "$work/donnees.pub" --destinataires-materiel "$work/materiel.pub" \
    --cle-signature "$work/signature"
}
legacy_stack ancien
expect_code 0 "ancienne disposition, volume packages-data absent : sauvegarde des paquets de server-data" \
  save_from ancien
grep -q 'volume packages-data absent' "$work/sortie" || fail "ancienne disposition non signalée"
b=$(ls -d "$work/sauv-ancien"/rmm-*Z | tail -n 1)
grep -q '^paquets_source=donnees-serveur$' "$b/manifeste.txt" || fail "ancienne disposition : source"
grep -q '^paquets_nombre=1$' "$b/manifeste.txt" || fail "ancienne disposition : nombre"
[ "$(members "$work/materiel.key" "$b/materiel-crypto.tar.age")" = \
  "agent-tls.crt agent-tls.key server-identity.key " ] || fail "ancienne disposition : matériel"
[ "$(members "$work/donnees.key" "$b/paquets.tar.age")" = "sha256/$pkg1 " ] \
  || fail "ancienne disposition : paquets $(members "$work/donnees.key" "$b/paquets.tar.age")"
ok "ancienne disposition : paquets sauvegardés à part (sans tmp/), matériel réduit à l'identité"
mkdir "$FAUX_ETAT/volumes/rmm_packages-data"
expect_code 3 "migration à moitié faite (volume créé, paquets restés dans server-data) : refus" \
  save_from ancien
grep -q 'Terminer la migration' "$work/sortie" || fail "refus sans indication de migration"
rmdir "$FAUX_ETAT/volumes/rmm_packages-data"

migrate() { sh "$backup_dir/migrer-paquets.sh" --compose-dir "$work/$1"; }
touch "$FAUX_ETAT/en-marche-rmm-server"
expect_code 5 "migration avec rmm-server en marche : refus" migrate ancien
[ -d "$FAUX_ETAT/volumes/rmm_server-data/packages/sha256" ] || fail "migration refusée : source touchée"
rm "$FAUX_ETAT/en-marche-rmm-server"
expect_code 0 "migration des paquets vers packages-data" migrate ancien
ms="$FAUX_ETAT/volumes/rmm_server-data"
mp="$FAUX_ETAT/volumes/rmm_packages-data"
[ "$(cat "$mp/sha256/$pkg1")" = MSI-faux-premier-paquet ] || fail "migration : paquet absent"
[ ! -e "$mp/tmp/0123456789abcdef" ] || fail "migration : tmp/ copié"
[ ! -e "$ms/packages" ] || fail "migration : packages/ laissé dans server-data"
[ "$(key_hash "$ms/server-identity.key")" = "$prod_key" ] || fail "migration : identité touchée"
grep -q 'compose create rmm-server' "$FAUX_ETAT/journal" || fail "migration : volume non créé par compose"
ok "migration : paquets dans packages-data et contrôlés, packages/ retiré de server-data, identité intacte"
expect_code 0 "migration rejouée : rien à déplacer" migrate ancien
grep -q 'rien à déplacer' "$work/sortie" || fail "migration rejouée : message"
sleep 1   # nom de sauvegarde à la seconde
expect_code 0 "sauvegarde après migration" save_from ancien
b=$(ls -d "$work/sauv-ancien"/rmm-*Z | tail -n 1)
grep -q '^paquets_source=volume$' "$b/manifeste.txt" || fail "après migration : source"
grep -q '^paquets_nombre=1$' "$b/manifeste.txt" || fail "après migration : nombre"
ok "après migration : paquets lus dans packages-data"

# Paquet corrompu dans la source : la migration échoue AVANT de supprimer quoi que ce soit.
legacy_stack ancien-corrompu
printf 'corrompu' > "$FAUX_ETAT/volumes/rmm_server-data/packages/sha256/$pkg1"
expect_code 4 "migration d'un paquet corrompu : refus" migrate ancien-corrompu
[ -f "$FAUX_ETAT/volumes/rmm_server-data/packages/sha256/$pkg1" ] \
  || fail "migration en échec : source supprimée"
ok "migration en échec : server-data intact"
expect_code 2 "migration, option inconnue : usage" sh "$backup_dir/migrer-paquets.sh" --nimporte

echo "tous les tests passent ($passed)"
