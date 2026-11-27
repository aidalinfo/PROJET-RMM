# syntax=docker/dockerfile:1.7
#
# Agent macOS (rmm-agent) : binaires x86_64 et arm64, binaire universel, archive .tar.gz avec
# install.sh, manifeste. NON signé, NON notarisé (lot 8 reporté). Doc : docs/exploitation/agent-macos.md.
#
#   docker build -f build/agent-macos/Dockerfile --build-arg GIT_COMMIT=$(git rev-parse HEAD) \
#                --output type=local,dest=dist .
#
# Compilation CROISÉE depuis Linux, SANS SDK Apple, par cargo-zigbuild : zig fournit l'éditeur de
# liens Mach-O, les en-têtes de la libc de macOS et les bibliothèques système en souches (.tbd). Ça
# ne marche que pour un binaire qui ne lie AUCUN framework : l'agent n'en lie pas (inventaire par
# les outils du système, ring compilé par zig cc, aléa par getentropy, libproc et getifaddrs de
# libSystem). finalize.sh le vérifie sur chaque binaire et refuse tout framework.
#
# clippy tourne ici pour les deux cibles Apple : c'est le seul endroit où le code
# `cfg(target_os = "macos")` (colle du cœur, binaire, PTY) est analysé avec `-D warnings` ; les
# tests de `rmm-agent-macos` tournent sous Linux dans `seve test`.

# Rust de rust-toolchain.toml (même empreinte que build/agent-linux/Dockerfile), Debian trixie.
FROM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS builder

# Versions épinglées (mêmes que l'agent Linux), archive de zig vérifiée par son SHA-256 publié.
ARG ZIG_VERSION=0.15.2
ARG ZIG_SHA256=02aa270f183da276e5b5920b1dac44a63f1a49e55050ebde3aecc9eb82f93239
ARG CARGO_ZIGBUILD_VERSION=0.23.4

# llvm : llvm-objdump (en-têtes Mach-O, bibliothèques liées) et llvm-lipo (architectures du binaire
# universel ; Debian ne crée pas son lien sans numéro de version) ; shellcheck pour install.sh et
# finalize.sh. Dépôts Debian en HTTPS (seul le port 443 sort des runners Sève).
RUN set -eu; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl llvm shellcheck xz-utils; \
    rm -rf /var/lib/apt/lists/*; \
    ln -s "$(ls -d /usr/lib/llvm-*/bin/llvm-lipo | head -n 1)" /usr/local/bin/llvm-lipo; \
    llvm-objdump --version | head -n 2; \
    llvm-lipo --version

RUN set -eu; \
    curl -fsSL -o /tmp/zig.tar.xz "https://ziglang.org/download/${ZIG_VERSION}/zig-x86_64-linux-${ZIG_VERSION}.tar.xz"; \
    echo "${ZIG_SHA256}  /tmp/zig.tar.xz" | sha256sum -c -; \
    mkdir -p /opt/zig; \
    tar -xJf /tmp/zig.tar.xz -C /opt/zig --strip-components=1; \
    ln -s /opt/zig/zig /usr/local/bin/zig; \
    rm /tmp/zig.tar.xz; \
    zig version

RUN cargo install --locked "cargo-zigbuild@${CARGO_ZIGBUILD_VERSION}"

WORKDIR /src
# rust-toolchain.toml n'est PAS placé dans /src : il y déclencherait l'installation des cibles
# Windows. On vérifie seulement que le Rust de l'image est bien la version qu'il fige.
COPY rust-toolchain.toml /tmp/rust-toolchain.toml
RUN set -eu; \
    channel=$(sed -n 's/^channel = "\(.*\)"/\1/p' /tmp/rust-toolchain.toml); \
    rustc --version | grep -q "^rustc ${channel} " \
      || { echo "rust-toolchain.toml fige ${channel} : mettre à jour l'image rust du Dockerfile" >&2; exit 1; }; \
    rustup component add clippy; \
    rustup target add x86_64-apple-darwin aarch64-apple-darwin

COPY build/agent-macos ./build/agent-macos
RUN shellcheck build/agent-macos/install.sh build/agent-macos/finalize.sh

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo fetch --locked

# Version minimale de macOS inscrite dans les binaires (LC_BUILD_VERSION). Plus basse que les
# versions supportées (26 et 27, voir la doc) : le binaire se lance aussi sur un système plus
# ancien, sans y être testé ni supporté.
ARG DEPLOYMENT_TARGET=13.0
ENV MACOSX_DEPLOYMENT_TARGET=${DEPLOYMENT_TARGET}

# Analyse du code macOS (cœur, colle, binaire, couche système et ses tests) pour les deux cibles.
RUN set -eu; \
    for target in x86_64-apple-darwin aarch64-apple-darwin; do \
      cargo-zigbuild clippy --locked --target "${target}" -p rmm-agent-macos --all-targets -- -D warnings; \
      cargo-zigbuild clippy --locked --target "${target}" -p rmm-agent --lib --bins -- -D warnings; \
    done

# Compilation : les deux architectures puis le binaire universel (lipo de cargo-zigbuild).
RUN set -eu; \
    start=$(date +%s); \
    cargo zigbuild --release --locked -p rmm-agent --bin rmm-agent --target universal2-apple-darwin; \
    echo "compilation universal2-apple-darwin : $(( $(date +%s) - start )) s"; \
    for target in x86_64-apple-darwin aarch64-apple-darwin; do \
      mkdir -p "/out/bin/${target}"; \
      cp "target/${target}/release/rmm-agent" "/out/bin/${target}/rmm-agent"; \
    done; \
    mkdir -p /out/bin/universal-apple-darwin; \
    cp target/universal2-apple-darwin/release/rmm-agent /out/bin/universal-apple-darwin/rmm-agent

# Signature Developer ID et notarisation (lot 8, reporté) : points d'accroche DÉSACTIVÉS par défaut.
# SIGN_COMMAND reçoit le chemin du binaire universel en dernier argument (ex. « rcodesign sign
# --p12-file … --code-signature-flags runtime ») ; NOTARIZE_COMMAND reçoit le binaire signé (ex.
# « rcodesign notary-submit --api-key-file … --wait »). Le manifeste est calculé APRÈS.
ARG SIGN_COMMAND=""
ARG NOTARIZE_COMMAND=""
ARG GIT_COMMIT=unknown
RUN SIGN_COMMAND="${SIGN_COMMAND}" NOTARIZE_COMMAND="${NOTARIZE_COMMAND}" GIT_COMMIT="${GIT_COMMIT}" \
    DEPLOYMENT_TARGET="${DEPLOYMENT_TARGET}" \
    sh build/agent-macos/finalize.sh /out Cargo.toml build/agent-macos/install.sh

# Étape finale : binaires, archive et manifeste, rien d'autre.
FROM scratch
COPY --from=builder /out/ /
