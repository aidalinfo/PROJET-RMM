# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Play App Signing : clé de production Android chiffrée pour Google par PEPK (build/agent-android/pepk.sh,
# docs/exploitation/agent-android.md § 8.3). Lancé une seule fois (04/12/2026) par play-signing-key.yml,
# retiré du dépôt après usage (issue #50) : à restaurer depuis l'historique git si Google redemande la clé.
# Le magasin et son mot de passe sont des secrets BuildKit (absents de l'image et de son historique) ;
# l'étape finale ne contient que la sortie chiffrée et son résumé.

# Même base que build/agent-android/Dockerfile (déjà en cache sur les runners), Debian trixie.
FROM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS pepk

# Même JDK que l'agent Android.
ARG JDK_URL=https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.21.1%2B2/OpenJDK17U-jdk_x64_linux_hotspot_17.0.21.1_2.tar.gz
ARG JDK_SHA256=0b0ac5eab6db6abaec68c9913bcddb31321e5da411c45073d520d9c125e6f7b4
# PEPK de Google (lien de la Play Console). Google ne publie pas d'empreinte : SHA-256 relevé le
# 03/12/2026 sur le fichier servi (Last-Modified : 15/08/2022, 9 136 653 octets).
ARG PEPK_URL=https://www.gstatic.com/play-apps-publisher-rapid/signing-tool/prod/pepk.jar
ARG PEPK_SHA256=aaccc0774b240aa5304bdad2a49865e92f229ca73209ecb6eaafe75dc858e24e

# script(1) (bsdutils, essentiel dans Debian) : pseudo-terminal pour le mot de passe ; openssl : essai.
RUN set -eu; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl openssl shellcheck; \
    rm -rf /var/lib/apt/lists/*; \
    command -v script

RUN set -eu; \
    curl -fsSL --proto "=https" -o /tmp/jdk.tar.gz "$JDK_URL"; \
    echo "$JDK_SHA256  /tmp/jdk.tar.gz" | sha256sum -c -; \
    mkdir -p /opt/jdk; \
    tar -xzf /tmp/jdk.tar.gz -C /opt/jdk --strip-components=1; \
    rm /tmp/jdk.tar.gz; \
    mkdir -p /opt/pepk; \
    curl -fsSL --proto "=https" -o /opt/pepk/pepk.jar "$PEPK_URL"; \
    echo "$PEPK_SHA256  /opt/pepk/pepk.jar" | sha256sum -c -
ENV JAVA_HOME=/opt/jdk
ENV PATH=/opt/jdk/bin:$PATH
ENV PEPK_JAR=/opt/pepk/pepk.jar

WORKDIR /src
COPY build/agent-android ./build/agent-android
RUN shellcheck build/agent-android/pepk.sh

# SIGNING et SIGNING_CERT_SHA256 entrent dans la clé de cache : une construction signée ne réutilise
# jamais une étape faite sans secrets (BuildKit ignore le contenu des secrets).
ARG SIGNING=""
ARG SIGNING_CERT_SHA256=""
RUN --mount=type=secret,id=android_signing_keystore --mount=type=secret,id=android_signing_password \
    set -eu; \
    require=0; [ "${SIGNING}" = "release" ] && require=1; \
    REQUIRE_RELEASE="$require" SIGNING_CERT_SHA256="${SIGNING_CERT_SHA256}" sh build/agent-android/pepk.sh /out

FROM scratch
COPY --from=pepk /out/ /
