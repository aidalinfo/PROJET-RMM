#!/bin/sh
# Tests de build/sccache/sccache-env.sh (cache de compilation Rust partagé sur S3,
# docs/exploitation/ci-cache-rust.md) et du montage dans les Dockerfiles et les workflows. Job
# `agent-build-scripts` de .seve/workflows/checks.yml.
#
# Les constructions de la CI ne passent que par une branche à la fois (secrets reçus ou non) et un S3 réel :
# ces cas couvrent toutes les branches du script, sans réseau ni S3 (un faux sccache note ses appels et les
# identifiants reçus).
#
#   sh build/sccache/tests/sccache-env.test.sh
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
script="$root/build/sccache/sccache-env.sh"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
log="$work/sortie.log"
envout="$work/env"
secrets="$work/secrets"
SCCACHE_CALLS="$work/sccache.calls"
SCCACHE_FAKE_FAIL="$work/demarrage-echoue"
SCCACHE_SECRETS_DIR="$secrets"
export SCCACHE_CALLS SCCACHE_FAKE_FAIL SCCACHE_SECRETS_DIR

mkdir -p "$work/bin" "$secrets"
cat > "$work/bin/sccache" << 'EOF'
#!/bin/sh
echo "$1 id=${AWS_ACCESS_KEY_ID:-} key=${AWS_SECRET_ACCESS_KEY:-}" >> "$SCCACHE_CALLS"
case "$1" in
  --start-server) [ ! -e "$SCCACHE_FAKE_FAIL" ] ;;
  --show-stats) echo "Compile requests 3" ;;
esac
EOF
chmod +x "$work/bin/sccache"

id=SCWFAUXIDENTIFIANT
key='fausse/cle+secrete*'
bucket=seau-de-livraison

failures=0
ok() { echo "ok - $1"; }
ko() {
  echo "ÉCHEC - $1" >&2
  failures=$((failures + 1))
  sed 's/^/      | /' "$log" >&2 2> /dev/null || true
  sed 's/^/      | sccache /' "$SCCACHE_CALLS" >&2 2> /dev/null || true
}
check() {
  label="$1"
  shift
  if "$@"; then ok "$label"; else ko "$label"; fi
}

# Environnement vierge (rien du runner : CARGO_INCREMENTAL, SCCACHE_*, AWS_*…), plus ce que le faux sccache
# et le script lisent.
clean_env() {
  env -i HOME="$work" SCCACHE_CALLS="$SCCACHE_CALLS" SCCACHE_FAKE_FAIL="$SCCACHE_FAKE_FAIL" \
    SCCACHE_SECRETS_DIR="$SCCACHE_SECRETS_DIR" "$@"
}
# run [options du shell] : sourcé par sh comme dans un RUN, environnement du RUN après coup dans $envout,
# puis sortie en code 3.
run() {
  rc=0
  : > "$SCCACHE_CALLS"
  clean_env PATH="$work/bin:$PATH" sh -c "${1:-}"' . "$1" && env > "$2"; exit 3' sh "$script" "$envout" > "$log" 2>&1 \
    || rc=$?
}
has() { grep -qx "$1" "$envout"; }
lacks() { ! grep -q "^$1=" "$envout"; }
calls() { cut -d' ' -f1 "$SCCACHE_CALLS" | tr '\n' ' '; }
sccache_vars() { grep -E '^(CARGO_INCREMENTAL|SCCACHE_(BUCKET|ENDPOINT|REGION|IDLE_TIMEOUT|S3_[A-Z_]*))=' "$envout" || true; }
inactive() { [ "$rc" -eq 3 ] && lacks RUSTC_WRAPPER && [ -z "$(sccache_vars)" ]; }
refused() { inactive && [ ! -s "$SCCACHE_CALLS" ]; }
no_leak() { ! grep -qF -e "$id" -e "$key" "$log"; }
secret() { if [ -n "$2" ]; then printf '%s' "$2" > "$secrets/$1"; else rm -f "$secrets/$1"; fi; }
silent() { [ ! -s "$log" ]; }

# --- Script -------------------------------------------------------------------------------------------
secret sccache_ak ''
secret sccache_sk ''
secret sccache_bucket ''
run
check "sans secret : rien d'exporté, sccache jamais appelé" refused
check "sans secret : rien d'affiché" silent
run 'set -eu;'
check "sans secret, sous set -eu (comme les RUN) : rien d'exporté, rien d'affiché" refused
check "sans secret, sous set -eu : rien d'affiché" silent
: > "$secrets/sccache_ak"
: > "$secrets/sccache_sk"
: > "$secrets/sccache_bucket"
run
check "secrets vides : comme sans secret" refused
check "secrets vides : rien d'affiché" silent

secret sccache_ak "$id"
printf '%s\n' "$key" > "$secrets/sccache_sk"
printf '%s\n' "$bucket" > "$secrets/sccache_bucket"
for opts in '' 'set -eu;'; do
  run "$opts"
  label="secrets valides${opts:+ sous set -eu}"
  check "$label : code de sortie du RUN gardé" [ "$rc" -eq 3 ]
  check "$label : RUSTC_WRAPPER=rustc-wrapper.sh" has RUSTC_WRAPPER=/usr/local/lib/rmm-sccache/rustc-wrapper.sh
  check "$label : CARGO_INCREMENTAL=0" has CARGO_INCREMENTAL=0
  check "$label : bucket reçu en secret" has "SCCACHE_BUCKET=$bucket"
  check "$label : endpoint de Scaleway" has SCCACHE_ENDPOINT=https://s3.fr-par.scw.cloud
  check "$label : région fr-par" has SCCACHE_REGION=fr-par
  check "$label : TLS" has SCCACHE_S3_USE_SSL=true
  check "$label : préfixe du dépôt" has SCCACHE_S3_KEY_PREFIX=sccache/projet-rmm/
  check "$label : identifiant hors de l'environnement de cargo" lacks AWS_ACCESS_KEY_ID
  check "$label : clé hors de l'environnement de cargo" lacks AWS_SECRET_ACCESS_KEY
  check "$label : le serveur reçoit les identifiants tels quels (fin de ligne ôtée, jokers gardés)" \
    grep -qxF -- "--start-server id=$id key=$key" "$SCCACHE_CALLS"
  check "$label : statistiques puis arrêt du serveur à la sortie" [ "$(calls)" = "--start-server --show-stats --stop-server " ]
  check "$label : statistiques affichées" grep -q 'Compile requests 3' "$log"
  check "$label : aucune valeur secrète dans le journal" no_leak
done

# Un secret manquant ou illisible sur les trois, dont le bucket seul absent : jamais de bucket par défaut.
for trio in "$id|$key|" "|$key|$bucket" "$id||$bucket" "||$bucket" "$id||" "|$key|" \
  "$id x|$key|$bucket" "$id|$key y|$bucket" "$id|$key|$bucket z"; do
  rest=${trio#*|}
  secret sccache_ak "${trio%%|*}"
  secret sccache_sk "${rest%%|*}"
  secret sccache_bucket "${rest#*|}"
  run 'set -eu;'
  check "paire incomplète ou illisible : refusée sans appeler sccache ni rien exporter" refused
  check "paire incomplète ou illisible : avertissement" grep -q 'attendus tous les trois' "$log"
  check "paire incomplète ou illisible : aucune valeur secrète dans le journal" no_leak
done

secret sccache_ak "$id"
secret sccache_sk "$key"
secret sccache_bucket "$bucket"
touch "$SCCACHE_FAKE_FAIL"
run 'set -eu;'
check "serveur qui ne démarre pas : build sans cache, rien d'exporté" inactive
check "serveur qui ne démarre pas : pas de statistiques" [ "$(calls)" = "--start-server " ]
check "serveur qui ne démarre pas : avertissement" grep -q "n'a pas démarré" "$log"
check "serveur qui ne démarre pas : aucune valeur secrète dans le journal" no_leak
rm "$SCCACHE_FAKE_FAIL"

rc=0
clean_env PATH=/usr/bin:/bin sh -c 'set -eu; . "$1" && env > "$2"; exit 3' sh "$script" "$envout" > "$log" 2>&1 || rc=$?
check "sccache absent de l'image : build sans cache" inactive
check "sccache absent de l'image : avertissement" grep -q 'sccache absent' "$log"

# --- rustc-wrapper.sh : un sccache qui lâche en cours de route ne fait jamais échouer cargo ---------------
wrapper="$root/build/sccache/rustc-wrapper.sh"
down="$work/sccache-down"
mkdir -p "$work/wbin"
cat > "$work/wbin/sccache" << 'EOF'
#!/bin/sh
case "$1" in --*) echo "sccache $1" >> "$SCCACHE_CALLS"; exit 0 ;; esac
echo sccache >> "$SCCACHE_CALLS"
[ ! -e "$SCCACHE_FAKE_FAIL" ] || exit 2
exec "$@"
EOF
cat > "$work/wbin/rustc" << 'EOF'
#!/bin/sh
echo "rustc $*" >> "$SCCACHE_CALLS"
[ "$1" != --casse ] || exit 101
EOF
chmod +x "$work/wbin/sccache" "$work/wbin/rustc"
# wrap <arguments de rustc> : l'enveloppe appelée comme par cargo.
wrap() {
  rc=0
  : > "$SCCACHE_CALLS"
  PATH="$work/wbin:$PATH" RMM_SCCACHE_DOWN="$down" sh "$wrapper" rustc "$@" > "$log" 2>&1 || rc=$?
}
calls_are() { [ "$(tr '\n' '|' < "$SCCACHE_CALLS")" = "$1" ]; }

wrap --crate-name 'a b'
check "enveloppe, sccache en marche : une seule compilation, par sccache" calls_are 'sccache|rustc --crate-name a b|'
check "enveloppe, sccache en marche : succès" [ "$rc" -eq 0 ]
check "enveloppe, sccache en marche : pas de témoin" [ ! -e "$down" ]
wrap --casse
check "enveloppe, erreur de rustc : code de rustc gardé" [ "$rc" -eq 101 ]
check "enveloppe, erreur de rustc : sccache pas mis en cause" [ ! -e "$down" ]
touch "$SCCACHE_FAKE_FAIL"
wrap --crate-name a
check "enveloppe, sccache en échec : rustc compile quand même" [ "$rc" -eq 0 ]
check "enveloppe, sccache en échec : avertissement" grep -q 'sans cache partagé' "$log"
wrap --crate-name b
check "enveloppe, crate suivante : rustc directement, sans rappeler sccache" calls_are 'rustc --crate-name b|'
wrap --casse
check "enveloppe sans sccache : code de rustc gardé" [ "$rc" -eq 101 ]
rm -f "$SCCACHE_FAKE_FAIL" "$down"

# Le RUN entier : sccache-env.sh démarre le serveur, qui tombe après la première crate.
rc=0
: > "$SCCACHE_CALLS"
clean_env PATH="$work/wbin:$PATH" sh -c 'set -eu; . "$1"; sh "$2" rustc a; touch "$SCCACHE_FAKE_FAIL"
  sh "$2" rustc b; sh "$2" rustc c; echo "fin du RUN"; [ -e "$RMM_SCCACHE_DOWN" ]; echo "$RMM_SCCACHE_DOWN" > "$3"' \
  sh "$script" "$wrapper" "$work/temoin" > "$log" 2>&1 || rc=$?
check "serveur tombé en pleine compilation : le RUN va au bout" sh -c '[ "$1" -eq 0 ] && grep -qx "fin du RUN" "$2"' sh "$rc" "$log"
check "serveur tombé en pleine compilation : chaque crate compilée, sccache abandonné après l'échec" \
  calls_are 'sccache --start-server|sccache|rustc a|sccache|rustc b|rustc c|sccache --stop-server|'
check "serveur tombé en pleine compilation : dit dans le journal, témoin effacé" \
  sh -c 'grep -q "tombé en cours" "$1" && [ -s "$2" ] && [ ! -e "$(cat "$2")" ]' sh "$log" "$work/temoin"
rm -f "$SCCACHE_FAKE_FAIL"

# --- Dockerfiles ----------------------------------------------------------------------------------------
# Instructions logiques (lignes de continuation `\` jointes, commentaires ôtés), une par ligne.
instructions() {
  awk '
    /^[[:space:]]*#/ { next }
    { line = $0; cont = sub(/\\[[:space:]]*$/, "", line); buf = buf line " " }
    !cont { if (buf ~ /[^[:space:]]/) print buf; buf = "" }
    END { if (buf ~ /[^[:space:]]/) print buf }
  ' "$1"
}
# RUN qui compilent (cargo build/test/clippy, y compris par zigbuild, xwin et ndk) : hors installation
# d'outils (cargo install), téléchargement (cargo fetch) et cache du SDK Microsoft (cargo xwin cache).
compile_runs() {
  instructions "$1" | grep '^RUN ' | grep -E 'cargo[ -](build|test|clippy|zigbuild|xwin build|ndk) ' || true
}
mount_ak='--mount=type=secret,id=sccache_ak,required=false'
mount_sk='--mount=type=secret,id=sccache_sk,required=false'
mount_bucket='--mount=type=secret,id=sccache_bucket,required=false'
source_line='. /usr/local/lib/rmm-sccache/sccache-env.sh;'
for dockerfile in server agent-linux agent-windows agent-macos agent-android; do
  file="$root/build/$dockerfile/Dockerfile"
  compile_runs "$file" > "$work/runs"
  n=$(wc -l < "$work/runs" | tr -d ' ')
  check "$dockerfile : au moins une étape cargo repérée ($n)" [ "$n" -gt 0 ]
  for mount in "$mount_ak" "$mount_sk" "$mount_bucket"; do
    check "$dockerfile : chaque étape cargo a $mount" \
      sh -c '! grep -vF -- "$1" "$2" | grep -q .' sh "$mount" "$work/runs"
  done
  # Signature, empaquetage, essais : aucune étape hors compilation ne reçoit un secret sccache.
  check "$dockerfile : secrets sccache montés par les seules étapes cargo" \
    [ "$(instructions "$file" | grep -c 'id=sccache_')" = "$n" ]
  check "$dockerfile : aucune étape cargo ne monte un autre secret (signature)" \
    sh -c '! grep -oE "type=secret,id=[a-z0-9_]+" "$1" | grep -qv "id=sccache_"' sh "$work/runs"
  check "$dockerfile : chaque étape cargo source sccache-env.sh" \
    sh -c '! grep -vF -- "$1" "$2" | grep -q .' sh "$source_line" "$work/runs"
  check "$dockerfile : sccache 0.20.1 téléchargé et vérifié par son SHA-256" \
    grep -qF 'ADD --checksum=sha256:c9f6c5a3ae84d9da0956b28c357a365827bda33f3383647fc0b67484c74a5ea9 https://github.com/mozilla/sccache/releases/download/v0.20.1/sccache-v0.20.1-x86_64-unknown-linux-musl.tar.gz' "$file"
  check "$dockerfile : scripts copiés dans l'image, exécutables" \
    grep -qxF 'COPY --chmod=0755 build/sccache/sccache-env.sh build/sccache/rustc-wrapper.sh /usr/local/lib/rmm-sccache/' "$file"
  for s in sccache-env.sh rustc-wrapper.sh; do
    check "$dockerfile : le contexte de construction contient $s" \
      grep -qxF "!build/sccache/$s" "$root/build/$dockerfile/Dockerfile.dockerignore"
  done
  check "$dockerfile : aucun identifiant S3 en ARG ni en ENV" \
    sh -c '! grep -Eqi "^(ARG|ENV) .*(SCCACHE|AWS_)" "$1"' sh "$file"
  check "$dockerfile : aucune étape cargo ne pose son propre trap EXIT" \
    sh -c '! grep -q "trap " "$1"' sh "$work/runs"
done

# --- Workflows -----------------------------------------------------------------------------------------
# Secrets PROPRES au dépôt, d'usage livraison seulement. Les SCCACHE_S3_* de l'organisation ont aussi l'usage
# `tests` : le code d'une tâche peut écrire dans leur bucket, un binaire livré ne doit donc jamais le lire.
ak_line="\${{ secrets.RMM_SCCACHE_S3_ACCESS_KEY_ID && format('sccache_ak={0}', secrets.RMM_SCCACHE_S3_ACCESS_KEY_ID) }}"
sk_line="\${{ secrets.RMM_SCCACHE_S3_SECRET_ACCESS_KEY && format('sccache_sk={0}', secrets.RMM_SCCACHE_S3_SECRET_ACCESS_KEY) }}"
bucket_line="\${{ secrets.RMM_SCCACHE_S3_BUCKET && format('sccache_bucket={0}', secrets.RMM_SCCACHE_S3_BUCKET) }}"
# Nombre d'étapes qui passent les secrets sccache, par workflow : toute construction Rust des workflows
# non appelés. checks.yml (workflow appelé) n'en a aucune : Sève y interdit `secrets.…`.
for expected in agent-linux:2 agent-windows:3 agent-windows-recette:1 agent-macos:3 agent-android:2 images:1 main:1 checks:0; do
  name=${expected%%:*}
  count=${expected#*:}
  file="$root/.seve/workflows/$name.yml"
  for line in "$ak_line" "$sk_line" "$bucket_line"; do
    check "$name.yml : $count étape(s) avec $line" [ "$(grep -cF -- "$line" "$file")" = "$count" ]
  done
  check "$name.yml : secrets sccache jamais dans build-args ni ailleurs que ces lignes" \
    [ "$(grep -c 'SCCACHE_S3_' "$file")" = "$((count * 3))" ]
done
shared_names() { grep -rnE '(^|[^A-Za-z0-9_])SCCACHE_S3_(ACCESS_KEY_ID|SECRET_ACCESS_KEY)' "$@"; }
echo 'x: ${{ secrets.SCCACHE_S3_ACCESS_KEY_ID }}' > "$work/partage.yml"
check "le contrôle des noms partagés les reconnaît" sh -c '[ -n "$1" ]' sh "$(shared_names "$work/partage.yml")"
check "aucun workflow ne lit les secrets sccache partagés de l'organisation" \
  [ -z "$(shared_names "$root/.seve/workflows")" ]
check "le bucket partagé n'est nommé ni dans un workflow, ni dans un Dockerfile, ni dans les scripts" \
  sh -c '! grep -rqF seve-ci-blobs "$1/.seve/workflows" "$1"/build/*/Dockerfile "$1"/build/sccache/*.sh' sh "$root"
# images.yml et main.yml : même `with:` pour l'étape serveur (main reprend l'image amd64 d'images.yml).
check "images.yml et main.yml : même montage sccache pour rmm-server" \
  sh -c 'grep -A3 "secrets: |" "$1" > "$3"; grep -A3 "secrets: |" "$2" > "$4"; cmp -s "$3" "$4"' sh \
  "$root/.seve/workflows/images.yml" "$root/.seve/workflows/main.yml" "$work/images.with" "$work/main.with"

if [ "$failures" -gt 0 ]; then
  echo "sccache-env.test : $failures échec(s)" >&2
  exit 1
fi
echo "sccache-env.test : tout est vert"
