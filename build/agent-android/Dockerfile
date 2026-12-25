# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Agent Android (lot 13, ADR 0020) : bibliothèque Rust `rmm-agent-android` pour arm64-v8a et x86_64
# (cargo-ndk), application Java assemblée SANS Gradle (android/build.sh : aapt2, javac, d8,
# zipalign, apksigner), APK signé (voie « serveur »), AAB signé (voie Google Play : bundletool,
# jarsigner) et manifeste. Doc : docs/exploitation/agent-android.md.
#
#   docker build -f build/agent-android/Dockerfile --build-arg GIT_COMMIT=$(git rev-parse HEAD) \
#                --output type=local,dest=dist .
#
# Signature : par la clé de PRODUCTION quand les secrets BuildKit android_signing_keystore (PKCS12 en
# base64) et android_signing_password sont fournis (runs de livraison : agent-android.yml) ; sinon APK
# de DÉBOGAGE signé par une clé jetable, marqué « -debug-NON-PUBLIABLE », construction verte quand
# même. Une seule clé de production pour toute la vie du produit (ADR 0020).
#
# Outils téléchargés en HTTPS et vérifiés par SHA-256 (empreintes relevées le 01/12/2026 sur les
# archives elles-mêmes ; le SHA-1 du catalogue de Google, repository2-3.xml, concorde) : archives
# directes de dl.google.com plutôt que `sdkmanager`, qui ne vérifie que le SHA-1 de son catalogue.
#
# clippy tourne ici pour les deux cibles Android : c'est le seul endroit où le code
# `cfg(target_os = "android")` est analysé ; les tests de `rmm-agent-android` tournent sous Linux
# dans `seve test`.

# Rust de rust-toolchain.toml (même empreinte que build/agent-macos/Dockerfile), Debian trixie.
FROM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS builder

# JDK 17 (Temurin) : javac, d8 et apksigner.
ARG JDK_URL=https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.21.1%2B2/OpenJDK17U-jdk_x64_linux_hotspot_17.0.21.1_2.tar.gz
ARG JDK_SHA256=0b0ac5eab6db6abaec68c9913bcddb31321e5da411c45073d520d9c125e6f7b4
# SDK Android : build-tools 36.0.0 et plateforme 36 (android.jar ; targetSdk 36 exigé par Google Play
# depuis le 31/08/2026), NDK r28c (pages de 16 Ko par défaut). Empreintes de build-tools et de la
# plateforme relevées le 03/12/2026 (SHA-1 du catalogue concordant).
ARG BUILD_TOOLS_VERSION=36.0.0
ARG BUILD_TOOLS_SHA256=5d9ac77fb6ff43d9da518a337b4fcf8f9097113df531d99ccefe80ef7ce8250b
ARG PLATFORM_SHA256=37607369a28c5b640b3a7998868d45898ebcb777565a0e85f9acf36f29631d2e
# bundletool (AAB de la voie Google Play) : SHA-256 publié par la release GitHub, relevé le 03/12/2026.
ARG BUNDLETOOL_VERSION=1.18.3
ARG BUNDLETOOL_SHA256=a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29
ARG NDK_VERSION=28.2.13676358
ARG NDK_SHA256=dfb20d396df28ca02a8c708314b814a4d961dc9074f9a161932746f815aa552f
ARG CARGO_NDK_VERSION=4.1.2

# Dépôts Debian en HTTPS (seul le port 443 sort des runners Sève).
RUN set -eu; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl shellcheck unzip zip; \
    rm -rf /var/lib/apt/lists/*

# Télécharge $1 dans $2 et vérifie son SHA-256 $3.
RUN printf '%s\n' '#!/bin/sh' 'set -eu' \
      'curl -fsSL --proto "=https" -o "$2" "$1"' \
      'echo "$3  $2" | sha256sum -c -' > /usr/local/bin/fetch-verified; \
    chmod 0755 /usr/local/bin/fetch-verified

RUN set -eu; \
    fetch-verified "$JDK_URL" /tmp/jdk.tar.gz "$JDK_SHA256"; \
    mkdir -p /opt/jdk; \
    tar -xzf /tmp/jdk.tar.gz -C /opt/jdk --strip-components=1; \
    rm /tmp/jdk.tar.gz
ENV JAVA_HOME=/opt/jdk
ENV PATH=/opt/jdk/bin:$PATH
RUN java -version

ENV ANDROID_HOME=/opt/android-sdk
ENV ANDROID_NDK_HOME=/opt/android-sdk/ndk/${NDK_VERSION}
RUN set -eu; \
    unpack() { \
      rm -rf /tmp/unpack; mkdir -p /tmp/unpack "$(dirname "$2")"; \
      unzip -q "$1" -d /tmp/unpack; rm "$1"; \
      mv /tmp/unpack/* "$2"; rm -rf /tmp/unpack; \
    }; \
    fetch-verified "https://dl.google.com/android/repository/build-tools_r36_linux.zip" /tmp/bt.zip "$BUILD_TOOLS_SHA256"; \
    unpack /tmp/bt.zip "$ANDROID_HOME/build-tools/$BUILD_TOOLS_VERSION"; \
    fetch-verified "https://dl.google.com/android/repository/platform-36_r02.zip" /tmp/platform.zip "$PLATFORM_SHA256"; \
    unpack /tmp/platform.zip "$ANDROID_HOME/platforms/android-36"; \
    fetch-verified "https://dl.google.com/android/repository/android-ndk-r28c-linux.zip" /tmp/ndk.zip "$NDK_SHA256"; \
    unpack /tmp/ndk.zip "$ANDROID_NDK_HOME"; \
    test -f "$ANDROID_HOME/platforms/android-36/android.jar"; \
    "$ANDROID_HOME/build-tools/$BUILD_TOOLS_VERSION/aapt2" version; \
    "$ANDROID_HOME/build-tools/$BUILD_TOOLS_VERSION/apksigner" --version; \
    grep -q "Pkg.Revision = ${NDK_VERSION}" "$ANDROID_NDK_HOME/source.properties"
ENV ANDROID_JAR=/opt/android-sdk/platforms/android-36/android.jar
ENV BUILD_TOOLS=/opt/android-sdk/build-tools/${BUILD_TOOLS_VERSION}
ENV READELF=/opt/android-sdk/ndk/${NDK_VERSION}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf

RUN set -eu; \
    mkdir -p /opt/bundletool; \
    fetch-verified "https://github.com/google/bundletool/releases/download/${BUNDLETOOL_VERSION}/bundletool-all-${BUNDLETOOL_VERSION}.jar" \
      /opt/bundletool/bundletool.jar "$BUNDLETOOL_SHA256"; \
    java -jar /opt/bundletool/bundletool.jar version
ENV BUNDLETOOL=/opt/bundletool/bundletool.jar

RUN cargo install --locked "cargo-ndk@${CARGO_NDK_VERSION}"

WORKDIR /src
# rust-toolchain.toml n'est PAS placé dans /src : il y déclencherait l'installation des cibles
# Windows. On vérifie seulement que le Rust de l'image est bien la version qu'il fige.
COPY rust-toolchain.toml /tmp/rust-toolchain.toml
RUN set -eu; \
    channel=$(sed -n 's/^channel = "\(.*\)"/\1/p' /tmp/rust-toolchain.toml); \
    rustc --version | grep -q "^rustc ${channel} " \
      || { echo "rust-toolchain.toml fige ${channel} : mettre à jour l'image rust du Dockerfile" >&2; exit 1; }; \
    rustup component add clippy; \
    rustup target add aarch64-linux-android x86_64-linux-android

COPY build/agent-android ./build/agent-android
COPY android ./android
RUN shellcheck android/build.sh build/agent-android/package.sh

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo fetch --locked

# sccache (cache de compilation partagé sur S3, docs/exploitation/ci-cache-rust.md) : binaire officiel
# musl, vérifié par son SHA-256 (même version dans les cinq Dockerfiles Rust), et le script qui ne
# l'active que si le job passe les secrets BuildKit `sccache_ak`, `sccache_sk` et `sccache_bucket`. Après `cargo fetch` :
# les couches au-dessus (outils, SDK) n'en dépendent pas.
ADD --checksum=sha256:c9f6c5a3ae84d9da0956b28c357a365827bda33f3383647fc0b67484c74a5ea9 https://github.com/mozilla/sccache/releases/download/v0.20.1/sccache-v0.20.1-x86_64-unknown-linux-musl.tar.gz /tmp/sccache.tar.gz
RUN tar -xzf /tmp/sccache.tar.gz -C /usr/local/bin --strip-components=1 \
      sccache-v0.20.1-x86_64-unknown-linux-musl/sccache \
 && rm /tmp/sccache.tar.gz \
 && sccache --version
COPY --chmod=0755 build/sccache/sccache-env.sh build/sccache/rustc-wrapper.sh /usr/local/lib/rmm-sccache/

# Segments ELF alignés sur 16 Ko (téléphones à pages de 16 Ko, exigé par Google Play depuis
# Android 15) : défaut du NDK r28, redit ici pour ne pas en dépendre.
ENV CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
ENV CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"

# Analyse du code Android (pont JNI, journal logcat, cœur) pour les deux cibles.
# sccache : seulement avec les trois secrets `sccache_*` (voir plus haut), ici comme à la
# compilation.
RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
    --mount=type=secret,id=sccache_bucket,required=false \
    set -eu; \
    . /usr/local/lib/rmm-sccache/sccache-env.sh; \
    cargo ndk -t arm64-v8a -t x86_64 --platform 29 clippy --locked -p rmm-agent-android --lib -- -D warnings

# Compilation : bibliothèques dans /out/jniLibs/<abi>/librmm_agent_android.so.
RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
    --mount=type=secret,id=sccache_bucket,required=false \
    set -eu; \
    . /usr/local/lib/rmm-sccache/sccache-env.sh; \
    start=$(date +%s); \
    cargo ndk -t arm64-v8a -t x86_64 --platform 29 -o /work/jniLibs build --release --locked -p rmm-agent-android; \
    echo "compilation Android : $(( $(date +%s) - start )) s"; \
    ls -l /work/jniLibs/*/

# APK et AAB signés, manifeste. SIGNING (« release » dans les runs qui reçoivent les secrets) et
# SIGNING_CERT_SHA256 (empreinte publique attendue) entrent dans la clé de cache de cette étape :
# BuildKit ignore le contenu des secrets, et une construction signée ne doit jamais réutiliser une
# étape construite sans eux.
ARG SIGNING=""
ARG SIGNING_CERT_SHA256=""
ARG GIT_COMMIT=unknown
RUN --mount=type=secret,id=android_signing_keystore --mount=type=secret,id=android_signing_password \
    set -eu; \
    echo "construction demandée : ${SIGNING:-débogage}"; \
    GIT_COMMIT="${GIT_COMMIT}" SIGNING_CERT_SHA256="${SIGNING_CERT_SHA256}" \
      sh build/agent-android/package.sh /out Cargo.toml /work/jniLibs; \
    if [ "${SIGNING}" = "release" ]; then \
      grep -q '"signing": "release"' /out/manifest.json \
        || { echo "construction signée demandée, mais secrets absents ou vides" >&2; exit 1; }; \
    fi

# Étape finale : APK, AAB et manifeste, rien d'autre.
FROM scratch
COPY --from=builder /out/ /
