# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Image du serveur `rmm-server` (crate crates/server) : instance unique, Linux en conteneur (CDC §9.1 b).
# linux/amd64 et linux/arm64 par compilation CROISÉE dans l'étape de construction, qui tourne toujours
# sur la plateforme de l'hôte ($BUILDPLATFORM) : aucune émulation QEMU. L'étape finale ne fait que
# copier (aucun RUN), elle se construit donc pour n'importe quelle plateforme sans émulation.
# Doc : docs/exploitation/installation.md, docs/exploitation/serveur.md.
#
#   docker buildx build -f build/server/Dockerfile --platform linux/amd64,linux/arm64 -t rmm-server .
#
# Aucun secret n'est nécessaire ni copié. Image finale : distroless « cc » (glibc, sans shell ni
# gestionnaire de paquets), compte non root 65532, rien n'est installé au démarrage (E1, S12).

# Rust de rust-toolchain.toml (même empreinte que build/agent-windows/Dockerfile), Debian trixie.
FROM --platform=$BUILDPLATFORM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS builder

ARG TARGETARCH
ARG BUILDARCH

# Compilateurs C et C++ de la cible : `ring` (TLS des agents, de sqlx) compile du C et de
# l'assembleur ; `openh264` (décodage H.264 du dépannage visuel des agents IA, ADR 0022) compile la
# source C++ d'OpenH264 (assembleur `nasm` facultatif, absent ici : repli en C++).
# Natif si la cible est l'hôte, sinon gcc/g++ croisés Debian et la libc de la cible.
# Dépôts Debian en HTTPS (seul le port 443 sort des runners Sève).
RUN set -eu; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    case "${TARGETARCH}" in \
      amd64) triple=x86_64-unknown-linux-gnu; gnu=x86_64-linux-gnu; deb=amd64 ;; \
      arm64) triple=aarch64-unknown-linux-gnu; gnu=aarch64-linux-gnu; deb=arm64 ;; \
      *) echo "architecture non prise en charge : ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    packages="gcc g++ libc6-dev"; \
    if [ "${TARGETARCH}" != "${BUILDARCH}" ]; then \
      packages="gcc-$(echo "${gnu}" | tr _ -) g++-$(echo "${gnu}" | tr _ -) libc6-dev-${deb}-cross"; \
    fi; \
    apt-get update; \
    apt-get install -y --no-install-recommends ${packages}; \
    rm -rf /var/lib/apt/lists/*; \
    rustup target add "${triple}"; \
    echo "${triple}" > /etc/rmm-target; \
    if [ "${TARGETARCH}" != "${BUILDARCH}" ]; then echo "${gnu}-gcc" > /etc/rmm-cc; else echo gcc > /etc/rmm-cc; fi; \
    if [ "${TARGETARCH}" != "${BUILDARCH}" ]; then echo "${gnu}-g++" > /etc/rmm-cxx; else echo g++ > /etc/rmm-cxx; fi

WORKDIR /src
# rust-toolchain.toml n'est PAS placé dans /src : il y déclencherait l'installation des cibles Windows.
# On vérifie seulement que le Rust de l'image est bien la version qu'il fige.
COPY rust-toolchain.toml /tmp/rust-toolchain.toml
RUN set -eu; \
    channel=$(sed -n 's/^channel = "\(.*\)"/\1/p' /tmp/rust-toolchain.toml); \
    rustc --version; \
    rustc --version | grep -q "^rustc ${channel} " \
      || { echo "rust-toolchain.toml fige ${channel} : mettre à jour l'image rust du Dockerfile" >&2; exit 1; }

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo fetch --locked
# Licence et notices (issue #257, AGPL-3.0) : LICENSE et NOTICE du dépôt, et les scripts qui produisent le
# dossier de licences de l'image (build/licences/).
COPY LICENSE NOTICE ./
COPY build/licences ./build/licences

# Le répertoire du matériel cryptographique est créé ici en 0700 au compte du service : un volume nommé
# monté dessus hérite de ce propriétaire et de ces droits à sa création. Le binaire reste à root.
RUN set -eu; \
    triple=$(cat /etc/rmm-target); \
    cc=$(cat /etc/rmm-cc); \
    cxx=$(cat /etc/rmm-cxx); \
    upper=$(echo "${triple}" | tr 'a-z-' 'A-Z_'); \
    lower=$(echo "${triple}" | tr '-' '_'); \
    export "CARGO_TARGET_${upper}_LINKER=${cc}" "CC_${lower}=${cc}" "CXX_${lower}=${cxx}"; \
    start=$(date +%s); \
    cargo build --release --locked -p rmm-server --target "${triple}"; \
    echo "compilation ${triple} : $(( $(date +%s) - start )) s"; \
    mkdir -p /rootfs/usr/local/bin /rootfs/var/lib/rmm-server /rootfs/var/lib/rmm-packages; \
    cp "target/${triple}/release/rmm-server" /rootfs/usr/local/bin/rmm-server; \
    chmod 0755 /rootfs/usr/local/bin/rmm-server; \
    chown 65532:65532 /rootfs/var/lib/rmm-server /rootfs/var/lib/rmm-packages; \
    chmod 0700 /rootfs/var/lib/rmm-server /rootfs/var/lib/rmm-packages; \
    ls -l /rootfs/usr/local/bin/rmm-server

# Dossier de licences de l'image (/usr/share/licenses/palmi/) : LICENSE, NOTICE, COPYRIGHT.txt, SOURCE.txt
# (code source correspondant, AGPL §6) et notices des crates embarquées dans rmm-server, produites d'après
# Cargo.lock (cargo tree, cible de l'image). GIT_COMMIT ici et non plus haut : il ne doit pas invalider le cache
# de la compilation.
ARG GIT_COMMIT=unknown
ARG SOURCE_REF=
ARG SOURCE_REPOSITORY=
RUN set -eu; \
    triple=$(cat /etc/rmm-target); \
    sh build/licences/inventaire-rust.sh rmm-server /tmp/rust-notices.txt "${triple}"; \
    GIT_COMMIT="${GIT_COMMIT}" SOURCE_REF="${SOURCE_REF}" SOURCE_REPOSITORY="${SOURCE_REPOSITORY}" sh build/licences/assembler.sh /rootfs/usr/share/licenses/palmi rmm-server \
      build/server/Dockerfile /tmp/rust-notices.txt; \
    grep -q 'openh264' /rootfs/usr/share/licenses/palmi/THIRD-PARTY-NOTICES.txt

# Étape finale : glibc de Debian 13 (celle du builder), compte « nonroot » (65532). L'image « cc »
# fournit aussi libstdc++ (OpenH264) ; la cible `smoke` le vérifie en lançant le binaire.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:29ee70762214fe8190cea04ef1c0a84a8365879e047ce8f911ae5a5ab2355fa2 AS runtime

ARG GIT_COMMIT=unknown
LABEL org.opencontainers.image.title="rmm-server" \
      org.opencontainers.image.description="Serveur de la plateforme RMM : écouteur agents et écouteur opérateur" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      org.opencontainers.image.source="https://github.com/aidalinfo/PROJET-RMM" \
      org.opencontainers.image.revision="${GIT_COMMIT}"

# COPY --from garde les propriétaires du builder : binaire à root, données au service.
COPY --from=builder /rootfs/ /

ENV RMM_DATA_DIR=/var/lib/rmm-server \
    RMM_AGENT_LISTEN=0.0.0.0:8443 \
    RMM_OPERATOR_LISTEN=0.0.0.0:8080
USER 65532:65532
VOLUME ["/var/lib/rmm-server"]
# 8443 : écouteur agents (TLS terminé par le serveur) ; 8080 : écouteur opérateur (HTTP, derrière le proxy).
EXPOSE 8443 8080
ENTRYPOINT ["/usr/local/bin/rmm-server"]
CMD ["serve"]

# Contrôle du dossier de licences de l'image FINALE (distroless : sans shell, on le lit depuis le builder) :
# cinq fichiers non vides, LICENSE et NOTICE identiques à ceux du dépôt, notices propres au serveur
# (OpenH264) et lien vers le source. Construire `check-licences` (ou `smoke`, qui en dépend) échoue sinon.
FROM builder AS check-licences
COPY --from=runtime /usr/share/licenses/palmi/ /final/
RUN set -eu; \
    for file in LICENSE NOTICE COPYRIGHT.txt SOURCE.txt THIRD-PARTY-NOTICES.txt; do \
      [ -s "/final/$file" ] || { echo "image : /usr/share/licenses/palmi/$file absent ou vide" >&2; exit 1; }; \
    done; \
    cmp /final/LICENSE LICENSE; \
    cmp /final/NOTICE NOTICE; \
    grep -q 'GNU AFFERO GENERAL PUBLIC LICENSE' /final/LICENSE; \
    grep -q 'SANS AUCUNE GARANTIE' /final/COPYRIGHT.txt; \
    grep -q 'openh264' /final/THIRD-PARTY-NOTICES.txt; \
    ! grep -qF '<version>' /final/SOURCE.txt; \
    grep -Eq '/archive/(refs/tags/v[0-9]+[.][0-9]+[.][0-9]+|[0-9a-f]{40})[.]tar[.]gz|NON CONFIGUR' /final/SOURCE.txt; \
    echo ok > /licences-ok

# Essai de fumée (cible `smoke`, construite par .seve/workflows/images.yml pour la plateforme de l'hôte) :
# les licences de l'image (check-licences) ; le binaire tourne dans l'image finale (bibliothèques présentes), sous le compte du service, et crée
# son matériel cryptographique dans RMM_DATA_DIR (droits du répertoire). Rien de ceci n'entre dans
# l'image publiée.
FROM runtime AS smoke
COPY --from=check-licences /licences-ok /tmp/licences-ok
RUN ["/usr/local/bin/rmm-server", "--help"]
RUN ["/usr/local/bin/rmm-server", "cert-fingerprint"]

# Image par défaut (dernière étape).
FROM runtime
