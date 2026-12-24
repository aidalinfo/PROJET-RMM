#!/bin/sh
# Tests de deploy/install.sh (issue #209), sans démon docker (faux-docker.sh) mais avec le VRAI git (dépôt
# local tagué), le vrai openssl, le vrai generate-secrets.sh et le VRAI `docker compose config`
# ($RMM_TEST_COMPOSE, binaire compose autonome) : dérivation des noms d'hôte (par défaut et libres),
# écriture de .env (0600, secrets jamais affichés, valeurs existantes gardées), refus des secrets en
# argument, amorçage par la CLI existante (amorcage/ en 0700, mot de passe par l'entrée standard),
# relance idempotente, vérification de santé (rouge et explicite si le DNS agents manque), mise à jour
# (sauvegarde exigée, empreinte comparée, pas de retour en arrière). DNS, ports, architecture, TLS et
# HTTP de l'hôte sont simulés par de faux getent, ip, ss, uname, curl et openssl s_client.
#
#   RMM_TEST_COMPOSE=/chemin/docker-compose sh deploy/tests/run.sh
#
# Échoue (jamais ne se saute) si git, openssl ou le binaire compose manquent.
# ls sur des chemins maîtrisés par le test (SC2012) ; `${…}` littéraux des expressions sed qui simulent
# l'ancien compose (SC2016) ; `A && B || fail` : fail sort, jamais de branche « else » involontaire (SC2015).
# shellcheck disable=SC2012,SC2016,SC2015
set -eu
# Les tests ci-dessous lisent les messages français ; la sélection de la langue a ses propres tests (fin de fichier).
LC_ALL=fr_FR.UTF-8
export LC_ALL

tests=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$tests/../.." && pwd)
install_sh=$repo/deploy/install.sh
for tool in git openssl awk sed; do
  command -v "$tool" >/dev/null 2>&1 || { echo "ÉCHEC : $tool introuvable" >&2; exit 1; }
done
[ -x "${RMM_TEST_COMPOSE:-}" ] || { echo "ÉCHEC : RMM_TEST_COMPOSE (binaire docker compose) manquant" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
passed=0

fail() { echo "ÉCHEC : $*" >&2; exit 1; }
ok() { passed=$((passed + 1)); echo "ok $passed - $*"; }

# expect_code <code> <libellé> <commande…> : sortie (stdout et stderr) dans $work/sortie.
expect_code() {
  want=$1
  label=$2
  shift 2
  set +e
  "$@" > "$work/sortie" 2>&1 < /dev/null
  got=$?
  set -e
  if [ "$got" != "$want" ]; then
    cat "$work/sortie" >&2
    fail "$label : code $got, attendu $want"
  fi
  ok "$label"
}
expect_output() { grep -qF -- "$1" "$work/sortie" || { cat "$work/sortie" >&2; fail "sortie sans « $1 »"; }; }
expect_no_output() { ! grep -qF -- "$1" "$work/sortie" || { cat "$work/sortie" >&2; fail "sortie avec « $1 »"; }; }
mode() { ls -ld "$1" | cut -c1-10; }

# --- Faux outils de l'hôte -----------------------------------------------------------------------------
real_openssl=$(command -v openssl)
bin=$work/bin
mkdir -p "$bin"
state=$work/etat
mkdir -p "$state"
export FAUX_STATE="$state"
: > "$state/dns"

# Certificats : celui de rmm-server (épinglé par les agents) et celui de la console (ACME simulé).
"$real_openssl" req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 365 -subj /CN=rmm-agents \
  -keyout "$work/agents.key" -out "$state/agents.pem" 2>/dev/null
"$real_openssl" req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 90 -subj /CN=console \
  -keyout "$work/console.key" -out "$state/console.pem" 2>/dev/null
fp=$("$real_openssl" x509 -in "$state/agents.pem" -outform DER | "$real_openssl" dgst -sha256 -r | sed 's/ .*//')
printf '%s\n' "$fp" > "$state/fp"

cat > "$bin/getent" <<'EOF'
#!/bin/sh
[ "$1" = ahosts ] || exit 2
awk -v n="$2" '$1 == n { print $2 "  STREAM " n; found = 1 } END { exit found ? 0 : 2 }' "$FAUX_STATE/dns"
EOF
cat > "$bin/ip" <<'EOF'
#!/bin/sh
echo "2: eth0    inet 192.0.2.10/24 brd 192.0.2.255 scope global eth0"
EOF
cat > "$bin/ss" <<'EOF'
#!/bin/sh
[ -f "$FAUX_STATE/port-pris" ] && echo "LISTEN 0 4096 0.0.0.0:443 0.0.0.0:*"
exit 0
EOF
cat > "$bin/uname" <<'EOF'
#!/bin/sh
[ "${1:-}" = -m ] && { echo "${FAUX_ARCH:-x86_64}"; exit 0; }
exec /usr/bin/env -i PATH=/usr/bin:/bin uname "$@"
EOF
cat > "$bin/curl" <<'EOF'
#!/bin/sh
for a; do url=$a; done
host=${url#https://}; host=${host%%/*}; host=${host%:*}
if awk -v n="$host" '$1 == n { f = 1 } END { exit f ? 0 : 1 }' "$FAUX_STATE/dns"; then printf 200; else printf 000; exit 6; fi
EOF
# openssl : s_client simulé (certificat choisi par le SNI, rien si l'hôte de connexion ne se résout pas
# ou si le passage TCP est cassé), tout le reste confié au vrai openssl.
cat > "$bin/openssl" <<EOF
#!/bin/sh
if [ "\${1:-}" = s_client ]; then
  connect="" sni=""
  while [ \$# -gt 0 ]; do
    case \$1 in -connect) connect=\$2; shift 2 ;; -servername) sni=\$2; shift 2 ;; *) shift ;; esac
  done
  host=\${connect%:*}
  case \$host in
    127.0.0.1) ;;
    *) awk -v n="\$host" '\$1 == n { f = 1 } END { exit f ? 0 : 1 }' "\$FAUX_STATE/dns" || exit 1 ;;
  esac
  case \$sni in
    *agents*) [ -f "\$FAUX_STATE/passage-casse" ] && cat "\$FAUX_STATE/console.pem" || cat "\$FAUX_STATE/agents.pem" ;;
    *) cat "\$FAUX_STATE/console.pem" ;;
  esac
  exit 0
fi
exec "$real_openssl" "\$@"
EOF
chmod 755 "$bin"/* "$tests/faux-docker.sh"
PATH="$bin:$PATH"
export PATH
export RMM_DOCKER="$tests/faux-docker.sh"
export RMM_INSTALL_TIMEOUT=10
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid

# --- Dépôt source tagué : v0.16.0 (noms imposés, comme la release publiée), v0.17.0 (ce code), v0.18.0 ----
src=$work/depot
mkdir -p "$src/build/server" "$src/build/console"
cp -R "$repo/deploy" "$src/deploy"
rm -f "$src/deploy/compose/.env"
rm -rf "$src/deploy/compose/amorcage"
cp "$repo/build/server/Dockerfile" "$src/build/server/Dockerfile"
cp "$repo/build/console/Dockerfile" "$src/build/console/Dockerfile"
# Le reste du dépôt (crates/, apps/…), qu'une installation par images publiques ne récupère pas.
mkdir -p "$src/crates" && echo "hors récupération" > "$src/crates/LISEZMOI"
git -C "$src" init -q
git -C "$src" config uploadpack.allowFilter true
# v0.16.0 : compose d'avant l'issue #209 (noms console./agents. en dur dans Caddy).
cp "$src/deploy/compose/docker-compose.yml" "$work/compose-actuel.yml"
sed -e 's/RMM_CONSOLE_HOST: .*/RMM_CONSOLE_HOST: console.${RMM_DOMAIN:?RMM_DOMAIN manquant}/' \
  -e 's/RMM_AGENTS_HOST: .*/RMM_AGENTS_HOST: agents.${RMM_DOMAIN:?RMM_DOMAIN manquant}/' \
  -e 's/\${RMM_CONSOLE_HOST:-console\.\(\${RMM_DOMAIN:?RMM_DOMAIN manquant}\)}/console.\1/g' \
  -e 's/\${RMM_AGENTS_HOST:-agents\.\(\${RMM_DOMAIN:?RMM_DOMAIN manquant}\)}/agents.\1/g' \
  "$work/compose-actuel.yml" > "$src/deploy/compose/docker-compose.yml"
! grep -q 'RMM_CONSOLE_HOST:-' "$src/deploy/compose/docker-compose.yml" || fail "compose v0.16.0 simulé mal formé"
git -C "$src" add -A && git -C "$src" commit -qm v0.16.0 && git -C "$src" tag v0.16.0
cp "$work/compose-actuel.yml" "$src/deploy/compose/docker-compose.yml"
git -C "$src" add -A && git -C "$src" commit -qm v0.17.0 && git -C "$src" tag v0.17.0
echo "v0.18.0" > "$src/deploy/VERSION-TEST"
git -C "$src" add -A && git -C "$src" commit -qm v0.18.0 && git -C "$src" tag v0.18.0
git -C "$src" tag v1.0.0-rc.1
export RMM_REPO_URL="file://$src"
export RMM_REGISTRY=registre.example.invalid/public
ok "dépôt source tagué (v0.16.0, v0.17.0, v0.18.0, v1.0.0-rc.1)"

# --- Fonctions pures -----------------------------------------------------------------------------------
(
  RMM_INSTALL_LIB=1
  # shellcheck source=deploy/install.sh
  . "$install_sh"
  for h in example.com console.example.com rmm-agents.exemple.fr a.b; do
    valid_hostname "$h" || fail "nom valide refusé : $h"
  done
  for h in localhost https://x.example.com x.example.com:443 x.example.com/ -x.example.com x..example.com X.example.com 'a b.fr' ''; do
    ! valid_hostname "$h" || fail "nom invalide accepté : $h"
  done
  valid_email alice.martin@example.com || fail "adresse valide refusée"
  for e in alice 'a"b@example.com' 'a b@example.com' a@b; do ! valid_email "$e" || fail "adresse invalide acceptée : $e"; done
  valid_label "Cabinet Dupont (interne)" || fail "libellé valide refusé"
  for l in 'a"b' 'a\b' "$(printf 'a\nb')" "$(printf 'a\tb')" ''; do ! valid_label "$l" || fail "libellé invalide accepté : $l"; done
  [ "$(version_cmp 0.16.0 0.17.0)" = -1 ] && [ "$(version_cmp 0.10.0 0.9.9)" = 1 ] && [ "$(version_cmp 1.2.3 1.2.3)" = 0 ] \
    || fail "version_cmp"
  [ "$(url_host https://console.example.com:8443/x)" = console.example.com ] && [ "$(url_host wss://a.example.com/agent)" = a.example.com ] \
    || fail "url_host"
  f=$work/env-test
  printf '%s\n' 'RMM_DOMAIN=example.com' '#RMM_SERVER_IMAGE=rmm-server:local' '#RMM_SERVER_IMAGE=autre' 'X=1' 'X=2' > "$f"
  umask 077
  env_set "$f" RMM_SERVER_IMAGE r/rmm-server:v1.2.3
  env_set "$f" X 3
  env_set "$f" NOUVELLE v
  [ "$(grep -c '^RMM_SERVER_IMAGE=' "$f")" = 1 ] && [ "$(sed -n 2p "$f")" = RMM_SERVER_IMAGE=r/rmm-server:v1.2.3 ] \
    || fail "env_set : exemple commenté non remplacé en place"
  [ "$(grep -c '^X=' "$f")" = 1 ] && [ "$(env_get "$f" X)" = 3 ] || fail "env_set : doublons"
  [ "$(tail -n 1 "$f")" = NOUVELLE=v ] || fail "env_set : clé absente non ajoutée"
  [ "$(mode "$f")" = -rw------- ] || fail "env_set : fichier hors 0600"
  env_set_checked "$f" RMM_DOMAIN exemple.fr
  [ "$(env_get "$f" RMM_DOMAIN)" = exemple.fr ] || fail "env_set_checked : valeur de modèle non remplacée"
  ( env_set_checked "$f" RMM_DOMAIN autre.fr ) 2>/dev/null && fail "env_set_checked : valeur existante changée en silence"
  [ "$(env_get "$f" RMM_DOMAIN)" = exemple.fr ] || fail "env_set_checked : valeur existante modifiée"
  exit 0
)
ok "fonctions : noms d'hôte, adresses, libellés, versions, URL, .env (0600, sans doublon, valeur existante gardée)"

# --- Arguments -----------------------------------------------------------------------------------------
expect_code 5 "mot de passe en argument refusé" sh "$install_sh" --domain example.test --admin-password 'Secret-en-argument-1'
expect_no_output 'Secret-en-argument-1'
expect_code 5 "mot de passe en argument refusé (forme --password=)" sh "$install_sh" --password='Secret-en-argument-2'
expect_no_output 'Secret-en-argument-2'
expect_code 2 "option inconnue" sh "$install_sh" --inconnue
expect_code 2 "domaine avec schéma refusé" sh "$install_sh" --domain https://example.test --admin-email a@example.test
expect_code 2 "console et agents sous le même nom refusés" sh "$install_sh" --domain example.test \
  --console-host rmm.example.test --agents-host rmm.example.test --admin-email a@example.test
expect_code 2 "adresse de l'administrateur manquante" sh "$install_sh" --dir "$work/x" --domain example.test --yes

# --- Installation, noms par défaut ---------------------------------------------------------------------
printf '%s\n' 'console.example.test 192.0.2.10' 'agents.example.test 192.0.2.10' > "$state/dns"
inst=$work/inst
expect_code 0 "installation (noms par défaut, mot de passe généré)" sh "$install_sh" --dir "$inst" --version 0.17.0 \
  --domain example.test --admin-email alice@example.test --admin-name "Alice Martin" --yes
c=$inst/deploy/compose
expect_output "Console              : https://console.example.test"
expect_output "Plan agent           : wss://agents.example.test/agent"
expect_output "Empreinte (--pin)    : $fp"
expect_output "amorcage/mot-de-passe-admin (0600)"
[ "$(git -C "$inst" describe --tags --exact-match)" = v0.17.0 ] || fail "dépôt pas au tag v0.17.0"
[ -f "$inst/build/server/Dockerfile" ] && [ -f "$inst/build/console/Dockerfile" ] && [ ! -e "$inst/crates" ] \
  || fail "récupération partielle attendue (deploy, build/server, build/console seulement)"
[ "$(mode "$c/.env")" = -rw------- ] || fail ".env hors 0600"
[ "$(mode "$c/amorcage")" = drwx------ ] || fail "amorcage/ hors 0700"
[ "$(mode "$c/amorcage/mot-de-passe-admin")" = -rw------- ] || fail "mot de passe généré hors 0600"
for name in POSTGRES_SUPERUSER_PASSWORD RMM_DB_PASSWORD RMM_DB_SERVER_PASSWORD RMM_DB_CONSOLE_DATA_PASSWORD BETTER_AUTH_SECRET; do
  value=$(sed -n "s/^$name=//p" "$c/.env")
  printf '%s\n' "$value" | grep -Eqx '[0-9a-f]{64}' || fail "$name non généré"
  ! grep -qF "$value" "$work/sortie" "$state/journal" || fail "$name affiché ou passé en argument"
done
grep -qx 'RMM_SERVER_IMAGE=registre.example.invalid/public/rmm-server:v0.17.0' "$c/.env" \
  && grep -qx 'RMM_CONSOLE_IMAGE=registre.example.invalid/public/rmm-console:v0.17.0' "$c/.env" \
  && grep -qx 'RMM_CADDY_IMAGE=registre.example.invalid/public/rmm-caddy:v0.17.0' "$c/.env" || fail "images publiques non posées"
grep -qx 'RMM_DOMAIN=example.test' "$c/.env" || fail "domaine non posé"
! grep -q '^RMM_CONSOLE_HOST=\|^RMM_AGENTS_HOST=' "$c/.env" || fail "noms par défaut : rien à écrire dans .env"
grep -q 'email: "alice@example.test"' "$c/amorcage/amorcage.yml" && grep -q 'from: generate' "$c/amorcage/amorcage.yml" \
  || fail "amorcage.yml"
grep -qx 'compose pull --quiet' "$state/journal" && grep -qx 'compose up -d --no-build' "$state/journal" \
  || fail "pull puis up --no-build attendus"
! grep -q '^compose build' "$state/journal" || fail "aucune construction avec les images publiques"
[ ! -s "$state/stdin" ] || fail "mot de passe généré : rien sur l'entrée standard"
ok "installation : .env 0600, amorcage/ 0700, images au tag, adresses lues dans la configuration, aucun secret affiché"

# Relance : rien de changé, pas de second amorçage.
before=$(cksum < "$c/.env")
: > "$state/journal"
expect_code 0 "relance de l'installation (idempotente)" sh "$install_sh" --dir "$inst" --version 0.17.0 \
  --domain example.test --admin-email alice@example.test --yes
expect_output "amorçage déjà fait"
[ "$before" = "$(cksum < "$c/.env")" ] || fail "relance : .env modifié"
! grep -q 'console-admin' "$state/journal" || fail "relance : amorçage rejoué"
expect_code 5 "relance avec un autre domaine refusée" sh "$install_sh" --dir "$inst" --version 0.17.0 --domain autre.test --yes
[ "$before" = "$(cksum < "$c/.env")" ] || fail "refus : .env modifié"
expect_code 5 "relance avec une autre version refusée (passer par update)" sh "$install_sh" --dir "$inst" --version 0.18.0 --yes

# --- Vérification de santé -----------------------------------------------------------------------------
expect_code 0 "check : instance saine" sh "$install_sh" check --dir "$inst"
expect_output "santé : OK"
expect_output "agents agents.example.test:443 : empreinte $fp"
printf '%s\n' 'console.example.test 192.0.2.10' > "$state/dns"
expect_code 1 "check : rouge si le DNS agents manque" sh "$install_sh" check --dir "$inst"
expect_output "DNS agents.example.test : ne se résout pas"
expect_output "ÉCHEC   agents agents.example.test:443"
expect_output "ok      passage TCP des agents en local"
printf '%s\n' 'console.example.test 192.0.2.10' 'agents.example.test 192.0.2.10' > "$state/dns"
: > "$state/passage-casse"
expect_code 1 "check : rouge si le certificat vu sur agents n'est pas celui de rmm-server" sh "$install_sh" check --dir "$inst"
expect_output "ÉCHEC   passage TCP des agents en local"
rm -f "$state/passage-casse"
cp "$c/.env" "$work/env-sain"
printf '%s\n' 'RMM_CONSOLE_URL=https://autre.example.test' >> "$c/.env"
expect_code 5 "check : URL de la console incohérente avec son nom refusée" sh "$install_sh" check --dir "$inst"
expect_output "ne désigne pas https://console.example.test"
cp "$work/env-sain" "$c/.env"
chmod 600 "$c/.env"

# --- Mise à jour ---------------------------------------------------------------------------------------
expect_code 5 "update : refusé sans sauvegarde" sh "$install_sh" update --dir "$inst" --version 0.18.0
mkdir -p "$work/sauvegardes-vides"
before=$(cksum < "$c/.env")
expect_code 1 "update : sauvegarde faite par le script en échec, rien de changé" env RMM_BACKUP_DIR="$work/sauvegardes-vides" \
  RMM_BACKUP_RECIPIENTS="$work/absent.pub" RMM_BACKUP_SIGNING_KEY="$work/absent.key" \
  sh "$install_sh" update --dir "$inst" --version 0.18.0
expect_output "sauvegarde en échec : mise à jour annulée"
[ "$before" = "$(cksum < "$c/.env")" ] && [ "$(git -C "$inst" describe --tags --exact-match)" = v0.17.0 ] \
  || fail "sauvegarde en échec : .env ou dépôt modifiés"
expect_code 5 "update : refusé sans sauvegarde récente" env RMM_BACKUP_DIR="$work/sauvegardes" \
  sh "$install_sh" update --dir "$inst" --version 0.18.0
mkdir -p "$work/sauvegardes/rmm-20261217T000000Z"
: > "$work/sauvegardes/rmm-20261217T000000Z/manifeste.txt.sig"
expect_code 5 "update : version antérieure refusée" env RMM_BACKUP_DIR="$work/sauvegardes" \
  sh "$install_sh" update --dir "$inst" --version 0.16.0
cp "$c/.env" "$work/env-avant-maj"
printf '%s\n' "0000000000000000000000000000000000000000000000000000000000000000" > "$state/fp-apres"
expect_code 1 "update : empreinte changée détectée" env RMM_BACKUP_DIR="$work/sauvegardes" \
  sh "$install_sh" update --dir "$inst" --version 0.18.0
expect_output "empreinte du certificat des agents changée"
# Retour à l'état d'avant cette tentative (dépôt, .env, empreinte).
printf '%s\n' "$fp" > "$state/fp"
git -C "$inst" checkout -q v0.17.0
cp "$work/env-avant-maj" "$c/.env"
chmod 600 "$c/.env"
expect_code 0 "update : sauvegarde récente acceptée, bascule au tag, images, empreinte, santé" \
  env RMM_BACKUP_DIR="$work/sauvegardes" sh "$install_sh" update --dir "$inst" --version 0.18.0
expect_output "sauvegarde récente : $work/sauvegardes/rmm-20261217T000000Z"
expect_output "v0.17.0 -> v0.18.0 : empreinte inchangée"
expect_output "santé : OK"
[ "$(git -C "$inst" describe --tags --exact-match)" = v0.18.0 ] || fail "dépôt pas au tag v0.18.0"
grep -qx 'RMM_CONSOLE_IMAGE=registre.example.invalid/public/rmm-console:v0.18.0' "$c/.env" || fail "images non mises à jour"
[ "$(mode "$c/.env")" = -rw------- ] || fail ".env hors 0600 après mise à jour"
expect_code 0 "update --sans-sauvegarde (même version) accepté avec avertissement" \
  sh "$install_sh" update --dir "$inst" --version 0.18.0 --sans-sauvegarde
expect_output "SANS sauvegarde"

# --- Noms d'hôte libres, mot de passe par fichier -------------------------------------------------------
rm -f "$state/up"
: > "$state/stdin"
printf '%s\n' 'rmm.example.test 192.0.2.10' 'rmm-agents.example.test 192.0.2.10' > "$state/dns"
printf '%s' 'Mot-de-passe-du-fichier-42' > "$work/mdp"
chmod 644 "$work/mdp"
expect_code 5 "fichier de mot de passe lisible par d'autres refusé" sh "$install_sh" --dir "$work/inst2" --version 0.17.0 \
  --domain example.test --console-host rmm.example.test --agents-host rmm-agents.example.test \
  --admin-email alice@example.test --admin-password-file "$work/mdp"
chmod 600 "$work/mdp"
expect_code 0 "installation (noms libres, mot de passe par fichier)" sh "$install_sh" --dir "$work/inst2" --version 0.17.0 \
  --domain example.test --console-host rmm.example.test --agents-host rmm-agents.example.test \
  --admin-email alice@example.test --admin-password-file "$work/mdp"
c2=$work/inst2/deploy/compose
expect_output "Console              : https://rmm.example.test"
expect_output "Plan agent           : wss://rmm-agents.example.test/agent"
expect_no_output "Mot-de-passe-du-fichier-42"
[ "$(cat "$state/stdin")" = Mot-de-passe-du-fichier-42 ] || fail "mot de passe non transmis par l'entrée standard"
! grep -qF 'Mot-de-passe-du-fichier-42' "$state/journal" "$c2/amorcage/amorcage.yml" "$c2/.env" || fail "mot de passe écrit ou en argument"
grep -q 'from: stdin' "$c2/amorcage/amorcage.yml" || fail "amorcage.yml : from: stdin attendu"
grep -qx 'RMM_CONSOLE_HOST=rmm.example.test' "$c2/.env" && grep -qx 'RMM_AGENTS_HOST=rmm-agents.example.test' "$c2/.env" \
  || fail "noms libres non posés dans .env"
# Toutes les adresses suivent la source unique (vrai docker compose config).
(cd "$c2" && "$RMM_TEST_COMPOSE" config) > "$work/config-libre.yml" 2>/dev/null
for line in 'RMM_CONSOLE_HOST: rmm.example.test' 'RMM_AGENTS_HOST: rmm-agents.example.test' \
  'BETTER_AUTH_URL: https://rmm.example.test' 'RMM_JWT_ISSUER: https://rmm.example.test' \
  'RMM_AGENT_PUBLIC_URL: wss://rmm-agents.example.test/agent' 'RMM_AGENT_TLS_HOSTNAMES: rmm-agents.example.test'; do
  grep -q "$line\$" "$work/config-libre.yml" || fail "noms libres : « $line » absent de docker compose config"
done
if grep -nE '(^|[^-a-z0-9])(console|agents)\.example\.test' "$work/config-libre.yml" >&2; then fail "noms libres : un nom par défaut reste (lignes ci-dessus)"; fi
expect_code 0 "check : noms libres" sh "$install_sh" check --dir "$work/inst2"
expect_output "agents rmm-agents.example.test:443"
rm -f "$work/config-libre.yml"
# Relance sans --version alors qu'une version plus récente existe : la version installée, pas la dernière.
expect_code 0 "relance sans --version : garde la version installée (v0.17.0, pas v0.18.0)" \
  sh "$install_sh" --dir "$work/inst2"
expect_output "version : 0.17.0"
expect_output "dépôt déjà au tag v0.17.0"
ok "noms libres : Caddy, URL de la console, émetteur, plan agent et certificat suivent RMM_CONSOLE_HOST / RMM_AGENTS_HOST"

# Rétrocompatibilité : un .env existant sans les nouvelles variables garde exactement les mêmes adresses.
(cd "$c" && "$RMM_TEST_COMPOSE" config) > "$work/config-defaut.yml" 2>/dev/null
for line in 'RMM_CONSOLE_HOST: console.example.test' 'RMM_AGENTS_HOST: agents.example.test' \
  'BETTER_AUTH_URL: https://console.example.test' 'RMM_JWT_ISSUER: https://console.example.test' \
  'RMM_AGENT_PUBLIC_URL: wss://agents.example.test/agent' 'RMM_AGENT_TLS_HOSTNAMES: agents.example.test'; do
  grep -q "$line\$" "$work/config-defaut.yml" || fail "noms par défaut : « $line » absent de docker compose config"
done
rm -f "$work/config-defaut.yml"
ok "rétrocompatibilité : sans RMM_CONSOLE_HOST ni RMM_AGENTS_HOST, adresses console./agents. inchangées"

# --- Conformité au profil candidat CSPN (check --profil cspn, issue #71) --------------------------------
(
  RMM_INSTALL_LIB=1
  # shellcheck source=deploy/install.sh
  . "$install_sh"
  internal='172.30.0.0/24 fd72:6d6d:0:0::/64'
  cidr() { # plages, attendu (règles séparées par des espaces, vide = admis)
    _got=$(cidr_findings "$1" "$internal" | awk '{ printf "%s%s", s, $1; s = " " }')
    [ "$_got" = "$2" ] || fail "cidr_findings « $1 » : « $_got », attendu « $2 »"
  }
  cidr '203.0.113.0/28 2001:db8:10::/64' ''
  cidr '203.0.113.7 2001:db8::1 10.0.0.0/8 192.168.1.0/24 2001:db8:1:2:3:4:5:6/128' ''
  cidr '0.0.0.0/0 ::/0' 'N2 N2'
  cidr '0.0.0.0/1 128.0.0.0/1 8000::/1' 'N2 N2 N2'
  cidr '172.16.0.0/12 172.30.0.10 172.30.0.128/25 fd00::/16 fd72:6d6d::10 fd72:6d6d:0:0:1::/80' 'N3 N3 N3 N3 N3'
  cidr 'fd72:6d6d:0:1::/64 172.30.1.0/24' ''
  cidr '203.0.113.0/40 203.0.113 203.0.113.256 203.0.113.01 exemple.fr 2001:db8::/129 2001:db8:::1 1::2::3 12345:: 1:2:3 10.0.0.0/8/9 10.0.0.0/' \
    'N5 N5 N5 N5 N5 N5 N5 N5 N5 N5 N5 N5'
  cidr '::ffff:203.0.113.4 ::ffff:cb00:7104/128' 'N5 N5'
  exit 0
)
ok "profil : plages admises, trop larges, recouvrant le réseau interne, illisibles"

# Le modèle remis à l'installateur, avec le vrai generate-secrets.sh et le vrai docker compose config.
p=$work/profil
git clone -q --branch v0.17.0 "file://$src" "$p" 2> /dev/null
pc=$p/deploy/compose
digest=$(printf '%064d' 0 | tr 0 a)
rm -f "$state/up"
cp "$pc/.env.cspn.example" "$pc/.env"
chmod 600 "$pc/.env"
sh "$pc/generate-secrets.sh" "$pc/.env" > /dev/null
profil() { expect_code "$1" "profil : $2" sh "$install_sh" check --profil cspn --dir "$p"; }
profil 1 "modèle sans les empreintes d'images : refusé"
expect_output "N12 : image de console non désignée par une empreinte"
sed "s/A_REMPLACER/$digest/" "$pc/.env" > "$work/env-profil"
regle() { # .env conforme, puis chaque CLÉ=VALEUR donnée remplace la sienne
  cp "$work/env-profil" "$pc/.env"
  chmod 600 "$pc/.env"
  for kv in "$@"; do
    sed "/^${kv%%=*}=/d" "$pc/.env" > "$work/env-suivant"
    printf '%s\n' "$kv" >> "$work/env-suivant"
    cat "$work/env-suivant" > "$pc/.env"
  done
}
regle
profil 0 "modèle complété, avant le premier démarrage : aucun écart"
expect_output "profil cspn : aucun écart refusé, 0 alerte(s)"
expect_output "pile arrêtée"
expect_no_output "ÉCHEC"
ecart() { # règle, code, libellé, CLÉ=VALEUR…
  want_rule=$1 want_code=$2 want_label=$3
  shift 3
  regle "$@"
  profil "$want_code" "$want_rule, $want_label"
  expect_output "$want_rule : "
}
ecart N1 1 "liste d'IP vide" 'RMM_CONSOLE_ALLOWED_CIDRS='
ecart N2 1 "liste ouverte à tous" 'RMM_CONSOLE_ALLOWED_CIDRS=0.0.0.0/0 ::/0'
ecart N3 1 "réseau interne compris" 'RMM_CONSOLE_ALLOWED_CIDRS=172.16.0.0/12'
ecart N3 1 "réseau interne déplacé" 'RMM_CONSOLE_ALLOWED_CIDRS=10.9.0.0/16' 'RMM_NETWORK_PREFIX=10.9.8'
ecart N4 1 "virgules" 'RMM_CONSOLE_ALLOWED_CIDRS=203.0.113.0/28,2001:db8:10::/64'
ecart N5 1 "plage illisible" 'RMM_CONSOLE_ALLOWED_CIDRS=203.0.113.0/40'
ecart N6 1 "URL en http" 'RMM_CONSOLE_URL=http://console.example.com'
ecart N7 1 "MCP servi" 'RMM_MCP_RESOURCE=https://console.example.com/mcp'
ecart N8 1 "mode hébergé" 'RMM_HOSTING_MODE=hosted'
ecart N9 0 "clé Stripe en auto-hébergement (alerte)" 'STRIPE_SECRET_KEY=valeur-stripe-factice'
expect_no_output "valeur-stripe-factice"
ecart N10 1 "formulaires" 'BREVO_API_KEY=valeur-brevo-factice'
expect_no_output "valeur-brevo-factice"
ecart N10 1 "Feedback Hub" 'RMM_FEEDBACK_ENDPOINT=https://feedback.example.com'
ecart N10 1 "inscription libre" 'RMM_SIGNUP_MODE=self-service'
ecart N11 1 "surcharge par COMPOSE_FILE" 'COMPOSE_FILE=docker-compose.yml:docker-compose.local.yml'
expect_output "configuration refusée par docker compose" # la surcharge locale exige RMM_SEED_PASSWORD
ecart N11 1 "port publié par la surcharge" 'COMPOSE_FILE=docker-compose.yml:docker-compose.local.yml' 'RMM_SEED_PASSWORD=factice'
expect_output "ports publiés en plus de 80 et 443 : rmm-server 8443"
ecart N12 1 "image par tag" 'RMM_CADDY_IMAGE=registre.example.invalid/public/rmm-caddy:v0.17.0'
ecart N16 0 "purge en mode test et journal bavard (alertes)" 'RMM_RETENTION_DRY_RUN=true' 'RMM_LOG=debug'
expect_output "2 alerte(s)"
regle
printf 'services: {}\n' > "$pc/docker-compose.override.yml"
profil 1 "N11, docker-compose.override.yml"
expect_output "N11 : surcharge de docker-compose.yml : docker-compose.override.yml"
rm -f "$pc/docker-compose.override.yml"
sed 's/RMM_TRUSTED_PROXIES: .*/RMM_TRUSTED_PROXIES: 0.0.0.0\/0/' "$pc/docker-compose.yml" > "$work/compose-modifie"
cat "$work/compose-modifie" > "$pc/docker-compose.yml"
profil 1 "N13, proxy de confiance élargi"
expect_output "N13 : proxys de confiance de console"
expect_output "N13 : fichiers livrés modifiés"
git -C "$p" checkout -q -- deploy
chmod 644 "$pc/.env"
profil 1 "N14, .env lisible par d'autres"
expect_output "N14 : "
chmod 600 "$pc/.env"
mkdir -m 700 "$pc/amorcage"
: > "$pc/amorcage/amorcage.yml"
profil 0 "amorcage/ sans secret restant"
expect_no_output "N15"
: > "$pc/amorcage/mot-de-passe-admin"
profil 0 "N15, mot de passe resté (alerte)"
expect_output "N15 : "
chmod 755 "$pc/amorcage"
profil 1 "N14, amorcage/ ouvert"
rm -rf "$pc/amorcage"

# Pile en marche : comparée à la configuration écrite.
(cd "$pc" && "$RMM_DOCKER" compose up -d)
profil 0 "pile en marche avec la configuration écrite"
expect_output "conteneurs en marche : mêmes images et mêmes réglages"
regle 'RMM_CONSOLE_ALLOWED_CIDRS='
(cd "$pc" && "$RMM_DOCKER" compose up -d)
regle
profil 1 ".env corrigé sans relance : la pile ouverte est signalée"
expect_output "le conteneur caddy ne tourne pas avec la configuration écrite (docker compose up -d --no-build) : RMM_PROXY_ALLOWED_IPS"
(cd "$pc" && "$RMM_DOCKER" compose up -d)
printf '%s\n' "$pc/docker-compose.yml,$pc/docker-compose.local.yml" > "$state/fichiers"
profil 1 "N11, pile lancée avec la surcharge locale"
expect_output "lancé avec d'autres fichiers Compose"
: > "$state/ps-refuse"
profil 1 "état des conteneurs illisible : jamais « conforme »"
rm -f "$state/ps-refuse" "$state/up"

printf '%s\n' 'LIGNE valeur-illisible-factice' >> "$pc/.env"
profil 1 "configuration refusée par compose : code 1, ligne de .env non recopiée"
expect_no_output "valeur-illisible-factice"
regle
for name in POSTGRES_SUPERUSER_PASSWORD RMM_DB_PASSWORD BETTER_AUTH_SECRET; do
  value=$(sed -n "s/^$name=//p" "$pc/.env")
  profil 0 "aucun secret affiché ni passé en argument ($name)"
  [ -n "$value" ] && ! grep -qF "$value" "$work/sortie" "$state/journal" || fail "profil : $name affiché ou en argument"
done
expect_code 0 "profil : messages en anglais" sh "$install_sh" check --profil cspn --lang en --dir "$p"
expect_output "cspn profile: no refused deviation"
expect_no_output "écart"
expect_code 2 "profil inconnu refusé" sh "$install_sh" check --profil autre --dir "$p"
expect_code 2 "--profil hors de check refusé" sh "$install_sh" update --profil cspn --version 0.18.0 --dir "$p"
expect_code 3 "profil : instance absente" sh "$install_sh" check --profil cspn --dir "$work/absent"

# --- Refus avant toute action --------------------------------------------------------------------------
expect_code 5 "noms libres refusés sur une version qui ne les lit pas (v0.16.0)" sh "$install_sh" --dir "$work/inst3" \
  --version 0.16.0 --domain example.test --console-host rmm.example.test --agents-host rmm-agents.example.test \
  --admin-email alice@example.test --yes
expect_output "ne lit pas RMM_CONSOLE_HOST"
[ ! -f "$work/inst3/deploy/compose/.env" ] || fail "refus : .env écrit quand même"
expect_code 3 "hôte arm64 sans --construire : arrêt expliqué" env FAUX_ARCH=aarch64 sh "$install_sh" --dir "$work/inst4" \
  --domain example.test --admin-email alice@example.test --yes
expect_output "linux/amd64 seulement"
expect_code 3 "Docker Engine trop ancien" env FAUX_DOCKER_VERSION=26.1.0 sh "$install_sh" --dir "$work/inst4" \
  --domain example.test --admin-email alice@example.test --yes
mkdir -p "$work/plein" && : > "$work/plein/fichier"
expect_code 5 "dossier d'installation non vide refusé" sh "$install_sh" --dir "$work/plein" --version 0.17.0 \
  --domain example.test --admin-email alice@example.test --yes
rm -f "$state/up"
: > "$state/port-pris"
expect_code 3 "port 443 déjà pris refusé" sh "$install_sh" --dir "$work/inst5" --version 0.17.0 \
  --domain example.test --admin-email alice@example.test --yes
rm -f "$state/port-pris"
expect_code 0 "version par défaut : dernier tag vX.Y.Z (pas une préversion)" sh "$install_sh" --dir "$work/inst6" \
  --domain example.test --admin-email alice@example.test --yes
expect_output "version : 0.18.0"

# --- Langue des messages (issue #249) : anglais par défaut, français si la locale commence par fr, --lang l'impose.
# Mêmes codes de sortie dans les deux langues ; --domain invalide (code 2) sert de sonde.
expect_code 2 "langue : LC_ALL=fr -> français" env LC_ALL=fr_FR.UTF-8 LANG=en_US.UTF-8 sh "$install_sh" --domain https://example.test
expect_output "erreur : --domain invalide"
expect_code 2 "langue : sans locale -> anglais" env -u LC_ALL -u LC_MESSAGES -u LANG sh "$install_sh" --domain https://example.test
expect_output "error: invalid --domain"
expect_no_output "erreur"
expect_code 2 "langue : LANG=en_US -> anglais" env -u LC_ALL -u LC_MESSAGES LANG=en_US.UTF-8 sh "$install_sh" --domain https://example.test
expect_output "error: invalid --domain"
expect_code 2 "langue : LANG=fr_FR -> français" env -u LC_ALL -u LC_MESSAGES LANG=fr_FR.UTF-8 sh "$install_sh" --domain https://example.test
expect_output "erreur : --domain invalide"
expect_code 2 "langue : LC_ALL prime sur LANG" env LC_ALL=C LANG=fr_FR.UTF-8 sh "$install_sh" --domain https://example.test
expect_output "error: invalid --domain"
expect_code 2 "langue : --lang fr prime sur la locale anglaise" env LC_ALL=en_US.UTF-8 sh "$install_sh" --lang fr --domain https://example.test
expect_output "erreur : --domain invalide"
expect_code 2 "langue : --lang en prime sur la locale française (placé après)" env LC_ALL=fr_FR.UTF-8 sh "$install_sh" --domain https://example.test --lang en
expect_output "error: invalid --domain"
expect_code 2 "langue : --lang=en" env LC_ALL=fr_FR.UTF-8 sh "$install_sh" --lang=en --domain https://example.test
expect_output "error: invalid --domain"
expect_code 2 "langue : --lang inconnue refusée" env LC_ALL=fr_FR.UTF-8 sh "$install_sh" --lang de
expect_output "--lang invalide : de"
expect_code 2 "langue : --lang inconnue refusée (anglais)" sh "$install_sh" --lang de --lang=de --domain x
expect_code 5 "langue : mot de passe en argument refusé, code identique en anglais" sh "$install_sh" --lang en --admin-password x
expect_output "no password on the command line"
expect_code 2 "langue : aide en anglais" sh "$install_sh" --lang en --help
expect_output "Self-hosted instance in one command"
expect_code 2 "langue : aide en français" sh "$install_sh" --lang fr --help
expect_output "Instance auto-hébergée en une commande"
rm -f "$state/up"
printf '%s\n' 'console.example.test 192.0.2.10' 'agents.example.test 192.0.2.10' > "$state/dns"
expect_code 0 "langue : installation en anglais (mêmes effets, mêmes codes)" sh "$install_sh" --lang en --dir "$work/inst7" --version 0.17.0 \
  --domain example.test --admin-email alice@example.test --yes
expect_output "Instance ready (v0.17.0)."
expect_output "Fingerprint (--pin)  : $fp"
expect_output "Admin password       : file"
expect_no_output "Instance prête"
expect_code 0 "langue : santé en anglais" sh "$install_sh" check --lang en --dir "$work/inst7"
expect_output "health: OK"
expect_output "ok      container caddy running"
echo "deploy/install.sh : $passed tests OK"
