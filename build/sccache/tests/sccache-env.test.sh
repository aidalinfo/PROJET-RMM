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
run
check "sans secret : rien d'exporté, sccache jamais appelé" refused
check "sans secret : rien d'affiché" silent
run 'set -eu;'
check "sans secret, sous set -eu (comme les RUN) : rien d'exporté, rien d'affiché" refused
check "sans secret, sous set -eu : rien d'affiché" silent
: > "$secrets/sccache_ak"
: > "$secrets/sccache_sk"
run
check "secrets vides : comme sans secret" refused
check "secrets vides : rien d'affiché" silent

secret sccache_ak "$id"
printf '%s\n' "$key" > "$secrets/sccache_sk"
for opts in '' 'set -eu;'; do
  run "$opts"
  label="secrets valides${opts:+ sous set -eu}"
  check "$label : code de sortie du RUN gardé" [ "$rc" -eq 3 ]
  check "$label : RUSTC_WRAPPER=sccache" has RUSTC_WRAPPER=sccache
  check "$label : CARGO_INCREMENTAL=0" has CARGO_INCREMENTAL=0
  check "$label : bucket" has SCCACHE_BUCKET=seve-ci-blobs-pulsemyit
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

for pair in "$id|" "|$key" "$id x|$key" "$id|$key y"; do
  secret sccache_ak "${pair%%|*}"
  secret sccache_sk "${pair#*|}"
  run 'set -eu;'
  check "paire incomplète ou illisible : refusée sans appeler sccache ni rien exporter" refused
  check "paire incomplète ou illisible : avertissement" grep -q 'attendus tous les deux' "$log"
  check "paire incomplète ou illisible : aucune valeur secrète dans le journal" no_leak
done

secret sccache_ak "$id"
secret sccache_sk "$key"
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
source_line='. /usr/local/lib/rmm-sccache/sccache-env.sh;'
for dockerfile in server agent-linux agent-windows agent-macos agent-android; do
  file="$root/build/$dockerfile/Dockerfile"
  compile_runs "$file" > "$work/runs"
  n=$(wc -l < "$work/runs" | tr -d ' ')
  check "$dockerfile : au moins une étape cargo repérée ($n)" [ "$n" -gt 0 ]
  check "$dockerfile : chaque étape cargo monte les deux secrets sccache (facultatifs)" \
    sh -c '! grep -vF -- "$1" "$3" | grep -q . && ! grep -vF -- "$2" "$3" | grep -q .' sh "$mount_ak" "$mount_sk" "$work/runs"
  check "$dockerfile : chaque étape cargo source sccache-env.sh" \
    sh -c '! grep -vF -- "$1" "$2" | grep -q .' sh "$source_line" "$work/runs"
  check "$dockerfile : sccache 0.20.1 téléchargé et vérifié par son SHA-256" \
    grep -qF 'ADD --checksum=sha256:c9f6c5a3ae84d9da0956b28c357a365827bda33f3383647fc0b67484c74a5ea9 https://github.com/mozilla/sccache/releases/download/v0.20.1/sccache-v0.20.1-x86_64-unknown-linux-musl.tar.gz' "$file"
  check "$dockerfile : script copié dans l'image" \
    grep -qF 'COPY build/sccache/sccache-env.sh /usr/local/lib/rmm-sccache/sccache-env.sh' "$file"
  check "$dockerfile : le contexte de construction contient le script" \
    grep -qxF '!build/sccache/sccache-env.sh' "$root/build/$dockerfile/Dockerfile.dockerignore"
  check "$dockerfile : aucun identifiant S3 en ARG ni en ENV" \
    sh -c '! grep -Eqi "^(ARG|ENV) .*(SCCACHE|AWS_)" "$1"' sh "$file"
  check "$dockerfile : aucune étape cargo ne pose son propre trap EXIT" \
    sh -c '! grep -q "trap " "$1"' sh "$work/runs"
done

# --- Workflows -----------------------------------------------------------------------------------------
ak_line="\${{ secrets.SCCACHE_S3_ACCESS_KEY_ID && format('sccache_ak={0}', secrets.SCCACHE_S3_ACCESS_KEY_ID) }}"
sk_line="\${{ secrets.SCCACHE_S3_SECRET_ACCESS_KEY && format('sccache_sk={0}', secrets.SCCACHE_S3_SECRET_ACCESS_KEY) }}"
# Nombre d'étapes qui passent les secrets sccache, par workflow : toute construction Rust des workflows
# non appelés. checks.yml (workflow appelé) n'en a aucune : Sève y interdit `secrets.…`.
for expected in agent-linux:2 agent-windows:3 agent-windows-recette:1 agent-macos:3 agent-android:2 images:1 main:1 checks:0; do
  name=${expected%%:*}
  count=${expected#*:}
  file="$root/.seve/workflows/$name.yml"
  check "$name.yml : $count étape(s) avec sccache_ak" [ "$(grep -cF -- "$ak_line" "$file")" = "$count" ]
  check "$name.yml : $count étape(s) avec sccache_sk" [ "$(grep -cF -- "$sk_line" "$file")" = "$count" ]
  check "$name.yml : secrets sccache jamais dans build-args ni ailleurs que ces lignes" \
    [ "$(grep -c 'SCCACHE_S3_' "$file")" = "$((count * 2))" ]
done
# images.yml et main.yml : même `with:` pour l'étape serveur (main reprend l'image amd64 d'images.yml).
check "images.yml et main.yml : même montage sccache pour rmm-server" \
  sh -c 'grep -A2 "secrets: |" "$1" > "$3"; grep -A2 "secrets: |" "$2" > "$4"; cmp -s "$3" "$4"' sh \
  "$root/.seve/workflows/images.yml" "$root/.seve/workflows/main.yml" "$work/images.with" "$work/main.with"

if [ "$failures" -gt 0 ]; then
  echo "sccache-env.test : $failures échec(s)" >&2
  exit 1
fi
echo "sccache-env.test : tout est vert"
