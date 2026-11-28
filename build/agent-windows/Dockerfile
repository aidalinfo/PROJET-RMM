# syntax=docker/dockerfile:1.7
#
# Construction croisée de l'agent Windows (rmm-agent.exe) depuis Linux, pour
# x86_64-pc-windows-msvc (cible n°1) et aarch64-pc-windows-msvc (CDC §9.2).
# Doc : docs/exploitation/binaires-agent.md.
#
#   docker build -f build/agent-windows/Dockerfile --build-arg GIT_COMMIT=$(git rev-parse HEAD) \
#                --output type=local,dest=dist .
#
# Aucun secret n'est nécessaire. L'étape finale ne contient que les binaires et manifest.json.

# Rust de rust-toolchain.toml, image épinglée par empreinte (Debian trixie : clang/LLVM 19).
FROM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS builder

ARG LLVM_VERSION=19
ARG CARGO_XWIN_VERSION=0.23.1

# clang-cl / lld-link / llvm-lib : compilation du code C de `ring` et édition des liens MSVC.
# Dépôts Debian en HTTPS (seul le port 443 sort des runners).
RUN sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      "clang-${LLVM_VERSION}" "lld-${LLVM_VERSION}" "llvm-${LLVM_VERSION}" \
 && rm -rf /var/lib/apt/lists/*
# Pilote `clang` qui traduit les options d'en-têtes de cargo-xwin pour `ring` en aarch64 (voir le
# script) ; placé devant LLVM dans le PATH.
ENV LLVM_BIN=/usr/lib/llvm-${LLVM_VERSION}/bin
COPY --chmod=0755 build/agent-windows/clang-wrapper.sh /usr/local/lib/rmm-xwin/clang
ENV PATH=/usr/local/lib/rmm-xwin:/usr/lib/llvm-${LLVM_VERSION}/bin:${PATH}

RUN cargo install --locked "cargo-xwin@${CARGO_XWIN_VERSION}"

# CRT et SDK Microsoft, téléchargés par xwin depuis les serveurs de Microsoft.
#
# LICENCE : en construisant cette image, nous ACCEPTONS EXPLICITEMENT la licence des Visual Studio
# Build Tools et du Windows SDK (https://go.microsoft.com/fwlink/?LinkId=2086102), condition de
# leur téléchargement par xwin. Ces fichiers ne restent que dans l'étape de construction : ils ne
# sont ni dans l'image finale ni redistribués.
ENV XWIN_ACCEPT_LICENSE=1 \
    XWIN_CACHE_DIR=/opt/xwin \
    XWIN_ARCH=x86_64,aarch64 \
    XWIN_VERSION=17 \
    XWIN_CROSS_COMPILER=clang-cl
RUN cargo xwin cache xwin && du -sh /opt/xwin && find /opt/xwin -maxdepth 3 -type d | head -20

WORKDIR /src
# Toolchain et cibles Windows de rust-toolchain.toml, dans une couche à part (réutilisée tant que le
# fichier ne change pas).
COPY rust-toolchain.toml ./
RUN rustup show active-toolchain \
 && rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo fetch --locked

ARG TARGETS="x86_64-pc-windows-msvc aarch64-pc-windows-msvc"
# Features Cargo de rmm-agent-windows-host. VIDE pour tout binaire livré (agent-windows.yml ne la
# passe pas). `recette` ne sert qu'à fabriquer un binaire de recette du retour arrière
# (docs/recette/retour-arriere-scm.md) : il échoue exprès sous le gestionnaire de services.
ARG CARGO_FEATURES=""
# CRT liée statiquement : un Windows vierge n'a pas VCRUNTIME140.dll (le binaire sortait en
# 0xC0000135 STATUS_DLL_NOT_FOUND). L'agent est un fichier unique, sans dépendance d'exécution
# (CDC §4.1, §9.2). La boucle refuse ensuite tout binaire qui importerait encore la CRT.
ENV CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" \
    CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static"
RUN set -eu; \
    for target in ${TARGETS}; do \
      start=$(date +%s); \
      if [ -n "${CARGO_FEATURES}" ]; then echo "ATTENTION : features ${CARGO_FEATURES} (binaire de recette, à ne pas livrer)"; fi; \
      cargo xwin build --release --locked -p rmm-agent-windows-host --target "${target}" \
        ${CARGO_FEATURES:+--features "${CARGO_FEATURES}"}; \
      echo "compilation ${target} : $(( $(date +%s) - start )) s"; \
      exe="target/${target}/release/rmm-agent-windows.exe"; \
      llvm-readobj --coff-imports "${exe}" | sed -n 's/^ *Name: //p' | sort -u > "/tmp/imports-${target}"; \
      echo "DLL importées (${target}) :"; cat "/tmp/imports-${target}"; \
      if grep -iqE '^(vcruntime|msvcp|ucrtbase|api-ms-win-crt-)' "/tmp/imports-${target}"; then \
        echo "${exe} dépend encore de la CRT redistribuable : refusé" >&2; exit 1; \
      fi; \
      mkdir -p "/out/${target}"; \
      cp "${exe}" "/out/${target}/rmm-agent.exe"; \
    done

# Signature (lot 8, reportée) : point d'accroche, DÉSACTIVÉ par défaut. SIGN_COMMAND reçoit le
# chemin de chaque binaire en dernier argument et doit REMPLACER toute signature existante
# (jsign --replace, ou osslsigncode remove-signature d'abord). Le manifeste est calculé APRÈS.
ARG SIGN_COMMAND=""
ARG GIT_COMMIT=unknown
COPY build/agent-windows/finalize.sh /usr/local/bin/finalize.sh
RUN SIGN_COMMAND="${SIGN_COMMAND}" GIT_COMMIT="${GIT_COMMIT}" sh /usr/local/bin/finalize.sh /out /src/Cargo.toml

# Étape finale : les binaires et le manifeste, rien d'autre.
FROM scratch
COPY --from=builder /out/ /
