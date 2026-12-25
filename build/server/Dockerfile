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

# Le répertoire du matériel cryptographique est créé ici en 0700 au compte du service : un volume nommé
# monté dessus hérite de ce propriétaire et de ces droits à sa création. Le binaire reste à root.
# sccache : seulement avec les trois secrets `sccache_*` (voir plus haut).
RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
    --mount=type=secret,id=sccache_bucket,required=false \
    set -eu; \
    . /usr/local/lib/rmm-sccache/sccache-env.sh; \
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

# Étape finale : glibc de Debian 13 (celle du builder), compte « nonroot » (65532). L'image « cc »
# fournit aussi libstdc++ (OpenH264) ; la cible `smoke` le vérifie en lançant le binaire.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS runtime

ARG GIT_COMMIT=unknown
LABEL org.opencontainers.image.title="rmm-server" \
      org.opencontainers.image.description="Serveur de la plateforme RMM : écouteur agents et écouteur opérateur" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      org.opencontainers.image.source="https://github.com/pulsemyit/Palmi" \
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

# Essai de fumée (cible `smoke`, construite par .seve/workflows/images.yml pour la plateforme de l'hôte) :
# le binaire tourne dans l'image finale (bibliothèques présentes), sous le compte du service, et crée
# son matériel cryptographique dans RMM_DATA_DIR (droits du répertoire). Rien de ceci n'entre dans
# l'image publiée.
FROM runtime AS smoke
RUN ["/usr/local/bin/rmm-server", "--help"]
RUN ["/usr/local/bin/rmm-server", "cert-fingerprint"]

# Image par défaut (dernière étape).
FROM runtime
