# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Agent macOS (rmm-agent) : binaires x86_64 et arm64, binaire universel, archive .tar.gz avec
# install.sh, manifeste. Signé par le certificat INTERNE quand les secrets de signature sont fournis
# (ADR 0017 ; sinon non signé), jamais notarisé. Doc : docs/exploitation/agent-macos.md.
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
# rcodesign (apple-codesign) : signature Mach-O depuis Linux (ADR 0017). Archive vérifiée par le SHA-256
# publié avec la version. Pas de préfixe RCODESIGN_ : rcodesign lit toute variable d'environnement
# RCODESIGN_* comme réglage (et refuse une clé inconnue).
ARG APPLE_CODESIGN_VERSION=0.29.0
ARG APPLE_CODESIGN_SHA256=dbe85cedd8ee4217b64e9a0e4c2aef92ab8bcaaa41f20bde99781ff02e600002

# llvm : llvm-objdump (en-têtes Mach-O, bibliothèques liées) et llvm-lipo (architectures du binaire
# universel ; Debian ne crée pas son lien sans numéro de version) ; shellcheck pour les scripts ;
# openssl pour la signature (lecture du .p12, essai avec un certificat jetable). Dépôts Debian en
# HTTPS (seul le port 443 sort des runners Sève).
RUN set -eu; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl llvm openssl shellcheck xz-utils; \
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

RUN set -eu; \
    name="apple-codesign-${APPLE_CODESIGN_VERSION}-x86_64-unknown-linux-musl"; \
    curl -fsSL -o /tmp/rcodesign.tar.gz \
      "https://github.com/indygreg/apple-platform-rs/releases/download/apple-codesign%2F${APPLE_CODESIGN_VERSION}/${name}.tar.gz"; \
    echo "${APPLE_CODESIGN_SHA256}  /tmp/rcodesign.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/rcodesign.tar.gz -C /tmp; \
    install -m 0755 "/tmp/${name}/rcodesign" /usr/local/bin/rcodesign; \
    rm -rf /tmp/rcodesign.tar.gz "/tmp/${name}"; \
    rcodesign --version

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
COPY tools/release/macos-signing-cert.sh ./tools/release/macos-signing-cert.sh
RUN shellcheck build/agent-macos/install.sh build/agent-macos/finalize.sh build/agent-macos/sign.sh \
      tools/release/macos-signing-cert.sh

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

# Version minimale de macOS inscrite dans les binaires (LC_BUILD_VERSION). Plus basse que les
# versions supportées (26 et 27, voir la doc) : le binaire se lance aussi sur un système plus
# ancien, sans y être testé ni supporté.
ARG DEPLOYMENT_TARGET=13.0
ENV MACOSX_DEPLOYMENT_TARGET=${DEPLOYMENT_TARGET}
# Place réservée après les commandes de chargement Mach-O : la tranche x86_64 sort de l'éditeur de liens
# sans signature ni marge, et rcodesign doit y ajouter LC_CODE_SIGNATURE (« insufficient room to write
# code signature load command » sans cette marge ; ADR 0017).
ENV CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS="-C link-arg=-Wl,-headerpad,0x1000"
ENV CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS="-C link-arg=-Wl,-headerpad,0x1000"

# Analyse du code macOS (cœur, colle, binaire, couche système et ses tests) pour les deux cibles.
# sccache : seulement avec les trois secrets `sccache_*` (voir plus haut), ici comme à la
# compilation.
RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
    --mount=type=secret,id=sccache_bucket,required=false \
    set -eu; \
    . /usr/local/lib/rmm-sccache/sccache-env.sh; \
    for target in x86_64-apple-darwin aarch64-apple-darwin; do \
      cargo-zigbuild clippy --locked --target "${target}" -p rmm-agent-macos --all-targets -- -D warnings; \
      cargo-zigbuild clippy --locked --target "${target}" -p rmm-agent --lib --bins -- -D warnings; \
    done

# Compilation : les deux architectures puis le binaire universel (lipo de cargo-zigbuild).
RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
    --mount=type=secret,id=sccache_bucket,required=false \
    set -eu; \
    . /usr/local/lib/rmm-sccache/sccache-env.sh; \
    start=$(date +%s); \
    cargo zigbuild --release --locked -p rmm-agent --bin rmm-agent --target universal2-apple-darwin; \
    echo "compilation universal2-apple-darwin : $(( $(date +%s) - start )) s"; \
    for target in x86_64-apple-darwin aarch64-apple-darwin; do \
      mkdir -p "/out/bin/${target}"; \
      cp "target/${target}/release/rmm-agent" "/out/bin/${target}/rmm-agent"; \
    done; \
    mkdir -p /out/bin/universal-apple-darwin; \
    cp target/universal2-apple-darwin/release/rmm-agent /out/bin/universal-apple-darwin/rmm-agent

# Essai de la chaîne de signature à CHAQUE construction, avec un certificat JETABLE généré ici par
# tools/release/macos-signing-cert.sh (jamais conservé : ni dans l'image finale, ni ailleurs) : le .p12
# produit est lisible par rcodesign, l'identifiant est posé sur les deux tranches d'une COPIE du
# binaire universel. Le binaire livré n'est signé que par le certificat de production (secrets).
RUN set -eu; \
    work=$(mktemp -d); \
    printf '%s\n' "certificat-jetable-de-la-construction" > "$work/pass"; \
    sh tools/release/macos-signing-cert.sh --out "$work/cert" --password-file "$work/pass" > "$work/gen.log"; \
    mkdir "$work/secrets"; \
    base64 < "$work/cert/rmm-agent-macos-signing.p12" | tr -d '\n' > "$work/secrets/macos_signing_p12"; \
    cp "$work/pass" "$work/secrets/macos_signing_password"; \
    sha1=$(openssl x509 -in "$work/cert/rmm-agent-macos-signing.crt" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g'); \
    cp /out/bin/universal-apple-darwin/rmm-agent "$work/rmm-agent"; \
    SIGNING_SECRETS_DIR="$work/secrets" SIGNING_CERT_SHA1="$sha1" sh build/agent-macos/sign.sh "$work/rmm-agent" > "$work/sign.log"; \
    if ! count=$(grep -c 'fr.aidalinfo.rmm-agent' "$work/sign.log"); then count=0; fi; \
    [ "$count" -ge 2 ] || { cat "$work/sign.log"; echo "essai de signature : identifiant absent d'une tranche" >&2; exit 1; }; \
    ! cmp -s /out/bin/universal-apple-darwin/rmm-agent "$work/rmm-agent" || { echo "essai de signature : binaire inchangé" >&2; exit 1; }; \
    SIGNING_CERT_SHA1="$sha1" sh build/agent-macos/verify.sh "$work/rmm-agent" > "$work/verify.log" \
      || { cat "$work/verify.log"; echo "essai de vérification : signature jetable refusée" >&2; exit 1; }; \
    SIGNING_CERT_SHA1="0000000000000000000000000000000000000000" sh build/agent-macos/verify.sh "$work/rmm-agent" > /dev/null 2>&1 \
      && { echo "essai de vérification : un autre certificat a été accepté" >&2; exit 1; }; \
    SIGNING_CERT_SHA1="$sha1" sh build/agent-macos/verify.sh /out/bin/universal-apple-darwin/rmm-agent > /dev/null 2>&1 \
      && { echo "essai de vérification : un binaire non signé a été accepté" >&2; exit 1; }; \
    SIGNING_SECRETS_DIR="$work/secrets" SIGNING_CERT_SHA1="0000000000000000000000000000000000000000" \
      sh build/agent-macos/sign.sh "$work/rmm-agent" > /dev/null 2>&1 \
      && { echo "essai de signature : un .p12 d'un autre certificat a été accepté" >&2; exit 1; }; \
    echo "essai de signature avec un certificat jetable : OK ($count mentions de l'identifiant)"; \
    rm -rf "$work"

# Signature par le certificat INTERNE (ADR 0017) quand les secrets BuildKit macos_signing_p12 et
# macos_signing_password sont fournis (runs de livraison : agent-macos.yml) ; sinon binaire non signé
# et construction verte. SIGNING_CERT_SHA1 (empreinte publique du certificat) entre dans la clé de cache
# de cette étape : BuildKit ignore le contenu des secrets, et une construction signée ne doit jamais
# réutiliser une étape construite sans eux. La signature est VÉRIFIÉE (verify.sh) avant d'être déclarée.
# Autre outil : secret BuildKit `signing`, fragment shell qui définit SIGN_COMMAND et VERIFY_COMMAND
# (obligatoire), prioritaire sur le certificat interne ; jamais un argument de construction, qui
# resterait dans l'historique de l'image (issue #39).
# NOTARIZE_COMMAND reste un point d'accroche désactivé (pas de Developer ID). Le manifeste est calculé
# APRÈS la signature.
ARG NOTARIZE_COMMAND=""
ARG SIGNING_CERT_SHA1=""
ARG GIT_COMMIT=unknown
RUN --mount=type=secret,id=macos_signing_p12 --mount=type=secret,id=macos_signing_password \
    --mount=type=secret,id=signing \
    set -eu; \
    SIGN_COMMAND=""; VERIFY_COMMAND=""; signing=none; \
    if [ -s /run/secrets/signing ]; then \
      [ -n "${SIGNING_CERT_SHA1}" ] || { echo "secret signing sans SIGNING_CERT_SHA1 : refusé (cache de BuildKit)" >&2; exit 1; }; \
      . /run/secrets/signing; \
      signing=custom; \
    elif [ -s /run/secrets/macos_signing_p12 ] && [ -s /run/secrets/macos_signing_password ]; then \
      SIGN_COMMAND="sh build/agent-macos/sign.sh"; VERIFY_COMMAND="sh build/agent-macos/verify.sh"; signing=internal; \
    else \
      echo "secrets de signature absents : binaire NON signé (signature ad hoc de l'éditeur de liens sur arm64)"; \
    fi; \
    SIGN_COMMAND="$SIGN_COMMAND" VERIFY_COMMAND="$VERIFY_COMMAND" SIGNING="$signing" \
    SIGNING_CERT_SHA1="${SIGNING_CERT_SHA1}" \
    NOTARIZE_COMMAND="${NOTARIZE_COMMAND}" GIT_COMMIT="${GIT_COMMIT}" \
    DEPLOYMENT_TARGET="${DEPLOYMENT_TARGET}" \
    sh build/agent-macos/finalize.sh /out Cargo.toml build/agent-macos/install.sh

# Étape finale : binaires, archive et manifeste, rien d'autre.
FROM scratch
COPY --from=builder /out/ /
