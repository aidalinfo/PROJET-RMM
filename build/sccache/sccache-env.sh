# shellcheck shell=sh
# Cache de compilation Rust partagé entre runners (sccache sur le S3 de Scaleway), pour les étapes cargo
# des Dockerfiles Rust (build/server, build/agent-linux, build/agent-windows, build/agent-macos,
# build/agent-android). Ces Dockerfiles n'ont aucun cache de `target` : sans sccache, chaque construction
# qui n'est pas reprise du cache de couches de BuildKit recompile tout. Secrets, workflows concernés,
# limites et expiration du préfixe : docs/exploitation/ci-cache-rust.md.
#
# Repris du montage de aidalinfo/seve-desktop (scripts/ci/sccache-env.sh, PR #55), avec une clé et un bucket
# PROPRES à ce dépôt, réservés à la livraison : un binaire livré ne lit jamais un cache que le code d'une
# tâche peut écrire. Pas de bucket par défaut, donc aucun repli sur celui que les dépôts partagent.
#
# Copié dans l'image en /usr/local/lib/rmm-sccache/sccache-env.sh. Usage, en tête d'un RUN qui monte les
# secrets BuildKit `sccache_ak`, `sccache_sk` et `sccache_bucket` (facultatifs) :
#   RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
#       --mount=type=secret,id=sccache_bucket,required=false \
#       set -eu; . /usr/local/lib/rmm-sccache/sccache-env.sh; cargo …
# Sourcé, jamais exécuté : il exporte l'environnement de sccache dans le shell du RUN. Il rend toujours 0,
# y compris sous `set -eu`.
#   - sans aucun des trois secrets (run qui ne les reçoit pas, runner qui n'est pas de confiance, build local) :
#     rien n'est exporté ni affiché, le build est celui d'avant ;
#   - un ou deux secrets sur trois, une valeur illisible, ou un serveur sccache qui ne démarre pas : un avertissement,
#     et rien n'est exporté non plus ;
#   - sinon : RUSTC_WRAPPER=rustc-wrapper.sh (sccache, et rustc seul si sccache échoue en cours de route),
#     CARGO_INCREMENTAL=0 (sccache refuse les crates incrémentales), et à la sortie du RUN, réussie ou non,
#     `sccache --show-stats` pour mesurer le taux de hit.
# Les identifiants ne vont qu'au serveur sccache, lancé ici : ils sont retirés de l'environnement du RUN
# avant cargo, et ne s'écrivent ni dans une couche ni dans le journal. Aucune valeur des secrets n'est
# affichée, même quand elle est illisible. LIMITE : le temps du RUN, les fichiers de /run/secrets restent
# lisibles par le code des dépendances exécuté à la compilation (build.rs, macros procédurales).
#
# Le RUN qui source ce script ne doit pas poser son propre `trap … EXIT` : il remplacerait celui-ci, et le
# serveur serait tué sans finir ses écritures.
#
# Chemins : les clés de sccache comptent les chemins absolus (répertoire de travail, --out-dir, sources des
# crates du registre). Ils sont les mêmes sur tous les runners : /src (WORKDIR), /usr/local/cargo
# (CARGO_HOME de l'image rust), Rust épinglé par l'empreinte de l'image.
# SCCACHE_SECRETS_DIR (tests seulement) : un autre dossier que /run/secrets.

# Valeur d'un secret : le fichier sans blancs autour ; vide si absent ou s'il contient un blanc.
sccache_env_read() {
  [ -s "$1" ] || return 0
  sccache_env_v=$(cat "$1")
  sccache_env_v=${sccache_env_v#"${sccache_env_v%%[![:space:]]*}"}
  sccache_env_v=${sccache_env_v%"${sccache_env_v##*[![:space:]]}"}
  case $sccache_env_v in
    *[[:space:]]*) echo '' ;;
    *) printf '%s' "$sccache_env_v" ;;
  esac
  unset sccache_env_v
}

sccache_env_main() {
  sccache_env_dir=${SCCACHE_SECRETS_DIR:-/run/secrets}
  [ -s "$sccache_env_dir/sccache_ak" ] || [ -s "$sccache_env_dir/sccache_sk" ] \
    || [ -s "$sccache_env_dir/sccache_bucket" ] || return 0
  if ! command -v sccache > /dev/null 2>&1; then
    echo "sccache : secrets présents mais sccache absent de l'image : build sans cache partagé" >&2
    return 0
  fi
  sccache_env_id=$(sccache_env_read "$sccache_env_dir/sccache_ak")
  sccache_env_key=$(sccache_env_read "$sccache_env_dir/sccache_sk")
  sccache_env_bucket=$(sccache_env_read "$sccache_env_dir/sccache_bucket")
  if [ -z "$sccache_env_id" ] || [ -z "$sccache_env_key" ] || [ -z "$sccache_env_bucket" ]; then
    echo "sccache : secrets sccache_ak, sccache_sk et sccache_bucket attendus tous les trois, d'une ligne sans blanc chacun" \
      "(docs/exploitation/ci-cache-rust.md) : build sans cache partagé" >&2
    unset sccache_env_id sccache_env_key sccache_env_bucket
    return 0
  fi

  export SCCACHE_BUCKET="$sccache_env_bucket" SCCACHE_ENDPOINT=https://s3.fr-par.scw.cloud \
    SCCACHE_REGION=fr-par SCCACHE_S3_USE_SSL=true SCCACHE_S3_KEY_PREFIX=sccache/projet-rmm/ \
    SCCACHE_IDLE_TIMEOUT=0
  unset sccache_env_bucket
  # Le serveur garde les identifiants pour tout le RUN (SCCACHE_IDLE_TIMEOUT=0 : il ne s'arrête pas entre
  # deux crates, un serveur relancé par un client n'aurait plus les identifiants). Sa sortie n'est pas
  # recopiée : une erreur du stockage peut citer la requête signée.
  if AWS_ACCESS_KEY_ID="$sccache_env_id" AWS_SECRET_ACCESS_KEY="$sccache_env_key" \
    sccache --start-server > /dev/null 2>&1; then
    unset sccache_env_id sccache_env_key
    export RUSTC_WRAPPER=/usr/local/lib/rmm-sccache/rustc-wrapper.sh CARGO_INCREMENTAL=0 \
      RMM_SCCACHE_DOWN="/tmp/rmm-sccache-down.$$"
    echo "sccache : cache partagé actif (S3, préfixe $SCCACHE_S3_KEY_PREFIX)" >&2
    trap 'sccache_env_end' EXIT
  else
    sccache_env_rc=$?
    unset sccache_env_id sccache_env_key SCCACHE_BUCKET SCCACHE_ENDPOINT SCCACHE_REGION SCCACHE_S3_USE_SSL \
      SCCACHE_S3_KEY_PREFIX SCCACHE_IDLE_TIMEOUT
    echo "sccache : le serveur n'a pas démarré (code $sccache_env_rc ; identifiants, bucket ou réseau) :" \
      "build sans cache partagé" >&2
  fi
  return 0
}

# Fin du RUN (trap EXIT) : le taux de hit, puis l'arrêt du serveur, qui finit ses écritures avant de rendre
# la main. Le code de sortie du RUN reste celui de ses commandes.
sccache_env_end() {
  if [ -e "$RMM_SCCACHE_DOWN" ]; then
    echo "sccache : tombé en cours d'étape, pas de statistiques" >&2
  else
    echo "sccache : statistiques de l'étape" >&2
    sccache --show-stats >&2 || true
  fi
  sccache --stop-server > /dev/null 2>&1 || true
  rm -f "$RMM_SCCACHE_DOWN"
}

sccache_env_main
