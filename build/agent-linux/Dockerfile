# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Agent Linux (rmm-agent) : binaires x86_64 et aarch64, paquets .deb et .rpm, manifeste.
# Doc : docs/exploitation/agent-linux.md.
#
#   docker build -f build/agent-linux/Dockerfile --build-arg GIT_COMMIT=$(git rev-parse HEAD) \
#                --output type=local,dest=dist .
#   docker build -f build/agent-linux/Dockerfile --target test-rocky9 .     # essai d'installation
#
# Compilation CROISÉE des deux architectures depuis l'hôte, sans émulation, par cargo-zigbuild : zig
# fournit l'éditeur de liens et des bibliothèques glibc de version choisie. Les binaires sont liés à
# glibc 2.34 (Rocky/AlmaLinux 9, la plus ancienne distribution supportée) : ils tournent sur toutes
# les distributions supportées, et finalize.sh refuse tout binaire qui exigerait une glibc plus
# récente. Aucun secret n'est nécessaire. L'étape finale ne contient que bin/, packages/ et
# manifest.json.

# Rust de rust-toolchain.toml (même empreinte que build/server/Dockerfile), Debian trixie.
FROM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS builder

# Versions épinglées, chaque archive vérifiée par son SHA-256 publié.
ARG ZIG_VERSION=0.15.2
ARG ZIG_SHA256=02aa270f183da276e5b5920b1dac44a63f1a49e55050ebde3aecc9eb82f93239
ARG CARGO_ZIGBUILD_VERSION=0.23.4
ARG NFPM_VERSION=2.48.0
ARG NFPM_SHA256=6d7f9a28b2f397934403950fcbba83f598b08d02edbe79a0815b3b4897341750

# readelf (binutils) pour le contrôle de glibc ; dépôts Debian en HTTPS (seul le port 443 sort des
# runners Sève).
RUN set -eu; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    apt-get update; \
    apt-get install -y --no-install-recommends binutils ca-certificates curl xz-utils; \
    rm -rf /var/lib/apt/lists/*

RUN set -eu; \
    curl -fsSL -o /tmp/zig.tar.xz "https://ziglang.org/download/${ZIG_VERSION}/zig-x86_64-linux-${ZIG_VERSION}.tar.xz"; \
    echo "${ZIG_SHA256}  /tmp/zig.tar.xz" | sha256sum -c -; \
    mkdir -p /opt/zig; \
    tar -xJf /tmp/zig.tar.xz -C /opt/zig --strip-components=1; \
    ln -s /opt/zig/zig /usr/local/bin/zig; \
    rm /tmp/zig.tar.xz; \
    zig version; \
    curl -fsSL -o /tmp/nfpm.tar.gz "https://github.com/goreleaser/nfpm/releases/download/v${NFPM_VERSION}/nfpm_${NFPM_VERSION}_Linux_x86_64.tar.gz"; \
    echo "${NFPM_SHA256}  /tmp/nfpm.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/nfpm.tar.gz -C /usr/local/bin nfpm; \
    rm /tmp/nfpm.tar.gz; \
    nfpm --version

RUN cargo install --locked "cargo-zigbuild@${CARGO_ZIGBUILD_VERSION}"

WORKDIR /src
# rust-toolchain.toml n'est PAS placé dans /src : il y déclencherait l'installation des cibles
# Windows. On vérifie seulement que le Rust de l'image est bien la version qu'il fige.
COPY rust-toolchain.toml /tmp/rust-toolchain.toml
RUN set -eu; \
    channel=$(sed -n 's/^channel = "\(.*\)"/\1/p' /tmp/rust-toolchain.toml); \
    rustc --version | grep -q "^rustc ${channel} " \
      || { echo "rust-toolchain.toml fige ${channel} : mettre à jour l'image rust du Dockerfile" >&2; exit 1; }; \
    rustup target add x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu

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

# glibc visée : celle de Rocky/AlmaLinux 9.
ARG GLIBC_MAX=2.34
ARG TARGETS="x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu"
# sccache : seulement avec les trois secrets `sccache_*` (voir plus haut).
RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
    --mount=type=secret,id=sccache_bucket,required=false \
    set -eu; \
    . /usr/local/lib/rmm-sccache/sccache-env.sh; \
    for target in ${TARGETS}; do \
      start=$(date +%s); \
      cargo zigbuild --release --locked -p rmm-agent --bin rmm-agent --target "${target}.${GLIBC_MAX}"; \
      echo "compilation ${target} : $(( $(date +%s) - start )) s"; \
      mkdir -p "/out/bin/${target}"; \
      cp "target/${target}/release/rmm-agent" "/out/bin/${target}/rmm-agent"; \
    done

COPY build/agent-linux ./build/agent-linux
RUN sh build/agent-linux/package.sh Cargo.toml

# Signature (lot 8, reportée ; pas de dépôt publié, donc pas de signature de dépôt) : point d'accroche
# DÉSACTIVÉ par défaut. Jamais par un argument de construction (il resterait dans l'historique de
# l'image, issue #39) : le secret BuildKit `signing`, monté le temps de cette seule étape, est un
# fragment shell qui définit SIGN_COMMAND et VERIFY_COMMAND (obligatoire avec elle). Les deux reçoivent
# le chemin de CHAQUE fichier distribué, binaires de mise à jour (bin/) et paquets, en dernier argument :
# tout est signé et vérifié, ou rien. SIGNING_ID (public : empreinte de la clé) est exigé avec le
# secret : il entre dans la clé de cache, car BuildKit ignore le contenu des secrets. Le manifeste est
# calculé APRÈS. Doc : docs/exploitation/agent-linux.md (« Signature »).
ARG SIGNING_ID=""
ARG GIT_COMMIT=unknown
RUN --mount=type=secret,id=signing \
    set -eu; \
    SIGN_COMMAND=""; VERIFY_COMMAND=""; \
    if [ -s /run/secrets/signing ]; then \
      [ -n "${SIGNING_ID}" ] || { echo "secret signing sans SIGNING_ID : refusé (cache de BuildKit)" >&2; exit 1; }; \
      . /run/secrets/signing; \
      echo "signature activée (SIGNING_ID ${SIGNING_ID})"; \
    fi; \
    SIGN_COMMAND="${SIGN_COMMAND}" VERIFY_COMMAND="${VERIFY_COMMAND}" GIT_COMMIT="${GIT_COMMIT}" \
    GLIBC_MAX="${GLIBC_MAX}" sh build/agent-linux/finalize.sh /out Cargo.toml

# Syntaxe de l'unité systemd, vérifiée par systemd lui-même (sans le lancer).
FROM builder AS verify-unit
RUN set -eu; \
    apt-get update; \
    apt-get install -y --no-install-recommends systemd; \
    rm -rf /var/lib/apt/lists/*; \
    install -m 0755 /out/bin/x86_64-unknown-linux-gnu/rmm-agent /usr/bin/rmm-agent; \
    install -m 0644 build/agent-linux/rmm-agent.service /usr/lib/systemd/system/rmm-agent.service; \
    systemd-analyze verify /usr/lib/systemd/system/rmm-agent.service; \
    systemd-analyze security --offline=true rmm-agent.service --no-pager || true

# Essais réels du lot 9 qui demandent root ou un serveur X, impossibles sur les runners de
# `seve test` (compte non root, ni Xvfb ni Xorg) :
# - bureau distant X11 contre Xvfb : capture GetImage, écrans RandR, injection XTEST, assistant
#   complet jusqu'à l'image clé en tuiles JPEG (crates/agent-linux/tests/x11.rs) ;
# - changement d'identité réel en root (contexte « utilisateur connecté ») : setgroups, setgid,
#   setuid vers `nobody` pour une commande et un terminal (crates/agent/src/exec/unix.rs, pty.rs).
FROM builder AS test-x11
RUN set -eu; \
    apt-get update; \
    apt-get install -y --no-install-recommends xvfb; \
    rm -rf /var/lib/apt/lists/*
# Écran choisi par Xvfb (`-displayfd`) et non imposé : en plus de /tmp/.X11-unix, Xvfb écoute sur une
# socket abstraite, qui vit dans l'espace réseau et non dans le système de fichiers du conteneur. Deux
# constructions simultanées sur le même runner se disputaient `:99` (« server already running »,
# run r_bzjopkqlj3iuqwgp de v0.2.0). Xvfb prend le premier écran libre et écrit son numéro sur le
# descripteur 3.
# sccache : seulement avec les trois secrets `sccache_*` (étape `builder`).
RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
    --mount=type=secret,id=sccache_bucket,required=false \
    set -eu; \
    . /usr/local/lib/rmm-sccache/sccache-env.sh; \
    Xvfb -displayfd 3 -screen 0 1280x800x24 -nolisten tcp 3>/tmp/xvfb.display >/tmp/xvfb.log 2>&1 & \
    for i in $(seq 300); do [ -s /tmp/xvfb.display ] && break; sleep 0.1; done; \
    [ -s /tmp/xvfb.display ] || { cat /tmp/xvfb.log; echo "Xvfb n'a pas démarré" >&2; exit 1; }; \
    display=":$(tr -d '[:space:]' < /tmp/xvfb.display)"; \
    echo "Xvfb sur l'écran $display"; \
    DISPLAY="$display" cargo test --locked -p rmm-agent-linux --test x11 -- --ignored --nocapture; \
    [ "$(id -u)" = 0 ]; \
    cargo test --locked -p rmm-agent --lib -- exec::unix pty --nocapture

# Essais d'installation réels (amd64 seulement : pas d'émulation sur les runners). Images épinglées.
FROM debian:12@sha256:1d04200c2ece1d4d75a2a6f8e11ebce7d86a2ae28b34bb2c9cbb3ee9f4953e75 AS test-debian12
COPY --from=builder /out/ /dist/
COPY --from=builder /test-packages/ /test-packages/
COPY build/agent-linux/test-install.sh /usr/local/bin/test-install.sh
RUN sh /usr/local/bin/test-install.sh deb debian

FROM debian:13@sha256:3cda3ca472ce45507a5109c6a3907093e24d9ae67d55954c9a07a45665dafba2 AS test-debian13
COPY --from=builder /out/ /dist/
COPY --from=builder /test-packages/ /test-packages/
COPY build/agent-linux/test-install.sh /usr/local/bin/test-install.sh
RUN sh /usr/local/bin/test-install.sh deb debian

FROM ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b AS test-ubuntu2404
COPY --from=builder /out/ /dist/
COPY --from=builder /test-packages/ /test-packages/
COPY build/agent-linux/test-install.sh /usr/local/bin/test-install.sh
RUN sh /usr/local/bin/test-install.sh deb ubuntu

FROM ubuntu:26.04@sha256:d66b366dac61b575bee2aef07e9c26e8070096fbe84a3d4d3eb0da069b5d76db AS test-ubuntu2604
COPY --from=builder /out/ /dist/
COPY --from=builder /test-packages/ /test-packages/
COPY build/agent-linux/test-install.sh /usr/local/bin/test-install.sh
RUN sh /usr/local/bin/test-install.sh deb ubuntu

FROM rockylinux/rockylinux:9@sha256:bb5755f96bec05ff26165e779ec843d7167544be9e50770508f307019a6d05c4 AS test-rocky9
COPY --from=builder /out/ /dist/
COPY --from=builder /test-packages/ /test-packages/
COPY build/agent-linux/test-install.sh /usr/local/bin/test-install.sh
RUN sh /usr/local/bin/test-install.sh rpm rocky

FROM almalinux:9@sha256:02df05719ef287ebd0df0a1eedb9172a00bd70703aed7b25660e426b8e0d6047 AS test-alma9
COPY --from=builder /out/ /dist/
COPY --from=builder /test-packages/ /test-packages/
COPY build/agent-linux/test-install.sh /usr/local/bin/test-install.sh
RUN sh /usr/local/bin/test-install.sh rpm almalinux

# Fedora : les deux versions maintenues (dnf5). Le même .rpm que Rocky/AlmaLinux 9.
FROM fedora:44@sha256:15da97ed9aa94dd3d92c3925eb89520f6c80e07ea7ee24cba848d1f8b6912b3e AS test-fedora44
COPY --from=builder /out/ /dist/
COPY --from=builder /test-packages/ /test-packages/
COPY build/agent-linux/test-install.sh /usr/local/bin/test-install.sh
RUN sh /usr/local/bin/test-install.sh rpm fedora

FROM fedora:45@sha256:a7d72ba2745b100a3351087472e5ee7b2450af7cf331e7673007e3817612839c AS test-fedora45
COPY --from=builder /out/ /dist/
COPY --from=builder /test-packages/ /test-packages/
COPY build/agent-linux/test-install.sh /usr/local/bin/test-install.sh
RUN sh /usr/local/bin/test-install.sh rpm fedora

# Étape finale : binaires, paquets et manifeste, rien d'autre.
FROM scratch
COPY --from=builder /out/ /
