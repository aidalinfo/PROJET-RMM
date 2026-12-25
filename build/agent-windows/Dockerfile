# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Construction croisée de l'agent Windows (rmm-agent.exe) depuis Linux, pour
# x86_64-pc-windows-msvc (cible n°1) et aarch64-pc-windows-msvc (CDC §9.2).
# Doc : docs/exploitation/binaires-agent.md.
#
#   docker build -f build/agent-windows/Dockerfile --build-arg GIT_COMMIT=$(git rev-parse HEAD) \
#                --output type=local,dest=dist .
#
# Aucun secret n'est nécessaire (sans eux : binaires non signés). Signature Azure Artifact Signing :
# secrets BuildKit azure_* (ADR 0032, agent-windows.yml). L'étape finale ne contient que les binaires et
# manifest.json.
#
# Deux étapes de travail (issue #291) : `builder` compile et exécute donc, en root, du code tiers (build.rs,
# macros procédurales, cargo-xwin) ; `sign`, seule à recevoir les secrets de signature, repart de l'image de base
# vierge et ne reprend de `builder` que /out. build/agent-windows/check-etape-secrets.sh le vérifie.

# Cibles construites puis signées (déclaré ici : commun aux deux étapes).
ARG TARGETS="x86_64-pc-windows-msvc aarch64-pc-windows-msvc"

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
# leur téléchargement par xwin. Les fichiers téléchargés restent dans l'étape de construction, mais du
# code de la CRT et de l'Universal CRT est lié statiquement (`+crt-static`, plus bas) : rmm-agent.exe en contient.
#
# Versions FIGÉES (issue #40) : manifeste Visual Studio 17, Windows SDK 10.0.26100 et CRT MSVC 14.44.17.14
# (les plus récents du manifeste au 2026-12-07). Sans elles, xwin prend les plus récents du jour et la
# construction change sans commit. Le contenu de chaque paquet est vérifié par xwin contre le SHA-256 du
# manifeste de Microsoft. Mise à jour : docs/exploitation/binaires-agent.md § 1.
ENV XWIN_ACCEPT_LICENSE=1 \
    XWIN_CACHE_DIR=/opt/xwin \
    XWIN_ARCH=x86_64,aarch64 \
    XWIN_VERSION=17 \
    XWIN_SDK_VERSION=10.0.26100 \
    XWIN_CRT_VERSION=14.44.17.14 \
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

ARG TARGETS
# Features Cargo de rmm-agent-windows-host. VIDE pour tout binaire livré (agent-windows.yml ne la
# passe pas). `recette` ne sert qu'à fabriquer un binaire de recette du retour arrière
# (docs/recette/retour-arriere-scm.md) : il échoue exprès sous le gestionnaire de services.
ARG CARGO_FEATURES=""
# CRT liée statiquement : un Windows vierge n'a pas VCRUNTIME140.dll (le binaire sortait en
# 0xC0000135 STATUS_DLL_NOT_FOUND). L'agent est un fichier unique, sans dépendance d'exécution
# (CDC §4.1, §9.2). La boucle refuse ensuite tout binaire qui importerait encore la CRT, ou une DLL
# hors de la liste blanche des DLL présentes sur Windows Server Core et Windows N (check-imports.sh,
# imports-autorisees.txt ; issue #44 : sas.dll et mfplat.dll importées, agent qui ne démarrait pas).
ENV CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" \
    CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static"
# Ressource VERSIONINFO (issue #154) : liée par le build.rs de rmm-agent-windows-host (llvm-rc de LLVM
# ci-dessus), donc AVANT la signature ; check-versioninfo.sh la contrôle ici, à la version du workspace.
COPY build/agent-windows/check-imports.sh build/agent-windows/imports-autorisees.txt \
     build/agent-windows/check-versioninfo.sh /usr/local/share/rmm-imports/
# sccache : seulement avec les trois secrets `sccache_*` (voir plus haut).
RUN --mount=type=secret,id=sccache_ak,required=false --mount=type=secret,id=sccache_sk,required=false \
    --mount=type=secret,id=sccache_bucket,required=false \
    set -eu; \
    . /usr/local/lib/rmm-sccache/sccache-env.sh; \
    version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1); \
    [ -n "${version}" ] || { echo "version introuvable dans Cargo.toml" >&2; exit 1; }; \
    for target in ${TARGETS}; do \
      start=$(date +%s); \
      if [ -n "${CARGO_FEATURES}" ]; then echo "ATTENTION : features ${CARGO_FEATURES} (binaire de recette, à ne pas livrer)"; fi; \
      cargo xwin build --release --locked -p rmm-agent-windows-host --target "${target}" \
        ${CARGO_FEATURES:+--features "${CARGO_FEATURES}"}; \
      echo "compilation ${target} : $(( $(date +%s) - start )) s"; \
      exe="target/${target}/release/rmm-agent-windows.exe"; \
      llvm-readobj --coff-imports "${exe}" | sed -n 's/^ *Name: //p' | sort -u > "/tmp/imports-${target}"; \
      echo "DLL importées (${target}) :"; cat "/tmp/imports-${target}"; \
      sh /usr/local/share/rmm-imports/check-imports.sh "/tmp/imports-${target}" \
        /usr/local/share/rmm-imports/imports-autorisees.txt || { echo "${exe} refusé" >&2; exit 1; }; \
      sh /usr/local/share/rmm-imports/check-versioninfo.sh "${exe}" "${version}" \
        || { echo "${exe} refusé" >&2; exit 1; }; \
      mkdir -p "/out/${target}"; \
      cp "${exe}" "/out/${target}/rmm-agent.exe"; \
    done

# Étape de signature, NEUVE (issue #291) : même image épinglée que `builder` mais vierge, jamais
# `FROM builder`. Elle porte des certificats d'autorité, nécessaires au dépôt Debian en HTTPS (debian:13
# n'en a pas) ; sa chaîne Rust ne sert pas. Rien de la compilation n'y entre, sauf /out plus bas.
FROM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS sign

# Outils de signature (ADR 0032) : changer de version ne recompile pas l'agent.
#   - jsign (Java) signe en Authenticode depuis Linux, y compris par Azure Artifact Signing
#     (`--storetype TRUSTEDSIGNING`) ; JRE de Debian (dépôt signé, HTTPS) ;
#   - osslsigncode vérifie la signature (chaîne, horodatage, signataire) : binaire officiel du projet,
#     la 2.9 de Debian refuse les horodatages de timestamp.acs.microsoft.com.
# Versions FIGÉES, archives vérifiées par SHA-256 (#40). Mise à jour : binaires-agent.md § 3.
ARG JSIGN_VERSION=7.6
ARG JSIGN_SHA256=6cf58aa080e7ff82656f320cff8d4a3bff30408df8766806dcba3740dd839fa5
ARG OSSLSIGNCODE_VERSION=2.16
ARG OSSLSIGNCODE_SHA256=109c711ac07fc2ce1e3756d6247d92bbf23e55c4aa809a4b34cca3c4f2913fc6
RUN set -eu; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl openjdk-21-jre-headless openssl; \
    rm -rf /var/lib/apt/lists/*; \
    mkdir -p /opt/jsign; \
    curl -fsSL -o /opt/jsign/jsign.jar \
      "https://github.com/ebourg/jsign/releases/download/${JSIGN_VERSION}/jsign-${JSIGN_VERSION}.jar"; \
    echo "${JSIGN_SHA256}  /opt/jsign/jsign.jar" | sha256sum -c -; \
    name="osslsigncode-${OSSLSIGNCODE_VERSION}-linux-amd64"; \
    curl -fsSL -o /tmp/osslsigncode.tar.gz \
      "https://github.com/mtrojnar/osslsigncode/releases/download/${OSSLSIGNCODE_VERSION}/${name}.tar.gz"; \
    echo "${OSSLSIGNCODE_SHA256}  /tmp/osslsigncode.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/osslsigncode.tar.gz -C /tmp; \
    install -m 0755 "/tmp/${name}/osslsigncode" /usr/local/bin/osslsigncode; \
    rm -rf /tmp/osslsigncode.tar.gz "/tmp/${name}"; \
    java -jar /opt/jsign/jsign.jar --version; \
    osslsigncode --version | head -n 2
ENV JSIGN_JAR=/opt/jsign/jsign.jar

# Scripts et données PUBLIQUES de la signature : profil, signataire attendu, racine Microsoft (son SHA-256
# est contrôlé contre signature-azure.conf).
COPY build/agent-windows/sign.sh build/agent-windows/verify.sh build/agent-windows/essai-signature.sh \
     build/agent-windows/signature-azure.conf build/agent-windows/microsoft-identity-verification-root-2020.pem \
     build/agent-windows/check-a-signer.sh build/agent-windows/finalize.sh Cargo.toml \
     /usr/local/lib/rmm-sign/
RUN set -eu; \
    . /usr/local/lib/rmm-sign/signature-azure.conf; \
    actual=$(openssl x509 -in /usr/local/lib/rmm-sign/microsoft-identity-verification-root-2020.pem -outform DER \
      | sha256sum | cut -d' ' -f1 | tr 'abcdef' 'ABCDEF'); \
    [ "$actual" = "$SIGNING_ROOT_SHA256" ] || { echo "racine Microsoft inattendue : $actual" >&2; exit 1; }

# Seule entrée venue de la compilation : les binaires à signer, un par cible et rien d'autre. Des données,
# jamais exécutées ici ; la version du manifeste vient du Cargo.toml du dépôt (ci-dessus).
ARG TARGETS
COPY --from=builder /out/ /out/
RUN sh /usr/local/lib/rmm-sign/check-a-signer.sh /out "${TARGETS}"

# Essai de la chaîne de signature à CHAQUE construction, secrets ou non : autorité jetable, vrai serveur
# d'horodatage, verify.sh qui accepte la bonne signature et refuse un autre signataire, un binaire non
# signé, une signature sans horodatage (essai-signature.sh). Sur une COPIE : /out n'est pas touché.
RUN sh /usr/local/lib/rmm-sign/essai-signature.sh /out/x86_64-pc-windows-msvc/rmm-agent.exe

# Signature, puis manifeste (calculé APRÈS). Jamais par un argument de construction (il resterait dans
# l'historique de l'image, issue #39) : des secrets BuildKit, montés le temps de cette seule étape.
#   1. secret `signing` (fragment shell qui définit SIGN_COMMAND et VERIFY_COMMAND) : outil
#      quelconque, prioritaire ; manifeste `signing: "custom"`. SIGN_COMMAND doit REMPLACER toute
#      signature existante (jsign --replace) ; VERIFY_COMMAND, obligatoire avec elle, la vérifie ;
#   2. secrets `azure_tenant_id`, `azure_client_id`, `azure_client_secret` (les trois, non vides) :
#      Azure Artifact Signing, sign.sh puis verify.sh (ADR 0032) ; manifeste `signing: "azure"` ;
#   3. aucun : binaires NON signés, construction verte ; manifeste `signing: "none"`.
# SIGNING_ID (public) est exigé avec un secret : il entre dans la clé de cache, car BuildKit ignore le
# contenu des secrets et une construction signée ne doit jamais reprendre une étape construite sans eux.
# Doc : docs/exploitation/binaires-agent.md § 3.
ARG SIGNING_ID=""
ARG GIT_COMMIT=unknown
RUN --mount=type=secret,id=signing \
    --mount=type=secret,id=azure_tenant_id \
    --mount=type=secret,id=azure_client_id \
    --mount=type=secret,id=azure_client_secret \
    set -eu; \
    SIGN_COMMAND=""; VERIFY_COMMAND=""; signing=none; \
    azure=0; for name in azure_tenant_id azure_client_id azure_client_secret; do \
      if [ -s "/run/secrets/${name}" ]; then azure=$((azure + 1)); fi; \
    done; \
    if [ -s /run/secrets/signing ]; then \
      [ -n "${SIGNING_ID}" ] || { echo "secret signing sans SIGNING_ID : refusé (cache de BuildKit)" >&2; exit 1; }; \
      . /run/secrets/signing; \
      signing=custom; \
    elif [ "$azure" = 3 ]; then \
      [ -n "${SIGNING_ID}" ] || { echo "secrets Azure sans SIGNING_ID : refusé (cache de BuildKit)" >&2; exit 1; }; \
      SIGN_COMMAND="sh /usr/local/lib/rmm-sign/sign.sh"; VERIFY_COMMAND="sh /usr/local/lib/rmm-sign/verify.sh"; \
      signing=azure; \
    elif [ "$azure" != 0 ]; then \
      echo "secrets Azure incomplets ($azure sur 3) : refusé" >&2; exit 1; \
    fi; \
    echo "signature : ${signing} (SIGNING_ID ${SIGNING_ID:-aucun})"; \
    SIGN_COMMAND="${SIGN_COMMAND}" VERIFY_COMMAND="${VERIFY_COMMAND}" SIGNING="${signing}" GIT_COMMIT="${GIT_COMMIT}" \
    sh /usr/local/lib/rmm-sign/finalize.sh /out /usr/local/lib/rmm-sign/Cargo.toml

# Étape finale : les binaires et le manifeste, rien d'autre.
FROM scratch
COPY --from=sign /out/ /
