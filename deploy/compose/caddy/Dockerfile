# syntax=docker/dockerfile:1.7@sha256:a57df69d0ea827fb7266491f2813635de6f17269be881f696fbfdf2d83dda33e
#
# Caddy avec le module layer4 (github.com/mholt/caddy-l4) : il aiguille agents.<domaine> en passage TCP
# (sans terminaison TLS) vers rmm-server, ce que le Caddy standard ne sait pas faire. Le binaire est
# compilé en croisé par Go sur la plateforme de l'hôte : linux/amd64 et linux/arm64 sans émulation.
#
# Contexte de construction : deploy/compose (docker-compose.yml le construit lui-même).
#
#   docker buildx build -f deploy/compose/caddy/Dockerfile deploy/compose                  # image (runtime)
#   docker buildx build -f deploy/compose/caddy/Dockerfile --target check deploy/compose    # vérifications
#
# La cible `check` valide le Caddyfile (`caddy validate`, réglages de production puis locaux), essaie
# son comportement sur 127.0.0.1 (test-proxy.sh), et vérifie docker-compose.yml et sa surcharge locale
# (`docker compose config`, sans démon Docker), et essaie les rôles PostgreSQL (postgres/test-roles.sh).

# Versions de Caddy (2.11.9) et de caddy-l4 (v0.1.3), et de toutes leurs dépendances : caddy/build/go.mod
# et go.sum, versionnés (issue #40 ; remplace `xcaddy build`, qui résolvait les dépendances à chaque
# construction sans go.sum). `-mod=readonly` : un go.sum incomplet ou altéré fait échouer, rien n'est
# résolu à la volée. GOTOOLCHAIN=auto : si l'image a un Go plus ancien que la directive `go` de go.mod,
# Go télécharge EXACTEMENT cette version, vérifiée par la base de sommes de contrôle de Go (port 443).
# Mise à jour (Go et réseau sur un job `seve run`, jamais en local) : dans caddy/build,
#   go get github.com/caddyserver/caddy/v2@v<version> github.com/mholt/caddy-l4@v<version> && go mod tidy
# puis rapatrier go.mod et go.sum, et monter les images `caddy:<version>-builder` et `caddy:<version>`
# ci-dessous (empreintes) à la même version de Caddy.
FROM --platform=$BUILDPLATFORM caddy:2.11.9-builder@sha256:cda07fe9d82728c7ac44d844306d435e98131423dc7b114f05a8a8ecfff94707 AS builder
ARG TARGETOS
ARG TARGETARCH
WORKDIR /src
COPY caddy/build/ ./
RUN GOOS=${TARGETOS} GOARCH=${TARGETARCH} CGO_ENABLED=0 GOTOOLCHAIN=auto GOFLAGS=-mod=readonly \
    go build -trimpath -ldflags '-s -w' -o /out/caddy . \
 && ls -l /out/caddy

# Dossier de licences de l'image (/usr/share/licenses/palmi/, issue #257, AGPL-3.0) : LICENSE et NOTICE du
# dépôt (copies octet pour octet, vérifiées par tools/licences/licences.test.mjs : le contexte de cette image est
# deploy/compose, LICENSE est hors contexte), avertissement, SOURCE.txt (avec le commit construit) et notices des
# modules Go du binaire. SOURCE.txt est calculé d'après le commit et la référence construits (composer-source.sh,
# même calcul que build/licences/assembler.sh) : jamais de `v<version>` littéral. GIT_COMMIT : après la compilation,
# pour ne pas en invalider le cache.
ARG GIT_COMMIT=
ARG SOURCE_REF=
ARG SOURCE_REPOSITORY=
COPY caddy/licences/ /licences/
RUN set -eu; \
    mkdir -p /licenses; \
    cp /licences/LICENSE /licences/NOTICE /licences/COPYRIGHT.txt /licenses/; \
    GIT_COMMIT="${GIT_COMMIT}" SOURCE_REF="${SOURCE_REF}" SOURCE_REPOSITORY="${SOURCE_REPOSITORY}" \
      sh /licences/composer-source.sh /licenses /licenses/SOURCE.txt; \
    GOOS=${TARGETOS} GOARCH=${TARGETARCH} CGO_ENABLED=0 GOTOOLCHAIN=auto GOFLAGS=-mod=readonly \
      sh /licences/inventaire-go.sh /src /tmp/go-notices.txt; \
    { printf 'NOTICES DES COMPOSANTS TIERS / THIRD-PARTY NOTICES — rmm-caddy\n\n'; cat /tmp/go-notices.txt; } \
      > /licenses/THIRD-PARTY-NOTICES.txt; \
    grep -q 'caddy-l4' /licenses/THIRD-PARTY-NOTICES.txt

FROM caddy:2.11.9@sha256:4851e54a46b206517c574821bb5cc67f170d2156041e9fbc4c9193b45e84a75b AS runtime
COPY --from=builder /out/caddy /usr/bin/caddy
COPY --from=builder /licenses/ /usr/share/licenses/palmi/
COPY caddy/Caddyfile /etc/caddy/Caddyfile

# --- Vérifications (cible `check`, construite par .seve/workflows/images.yml) -----------------------

# Le Caddyfile se charge et ses modules se provisionnent (layer4 compris), avec les réglages de
# production puis ceux du mode local. L'image elle-même sert : construire `check` pour la plateforme de
# l'hôte (linux/amd64 sur les runners), sans quoi ce RUN demanderait une émulation.
FROM runtime AS check-caddy
RUN caddy version && caddy list-modules | grep -E '^layer4\.handlers\.proxy$'
# Licences de l'image (issue #257) : cinq fichiers non vides, texte de l'AGPL, lien vers le source.
RUN set -eu; \
    for file in LICENSE NOTICE COPYRIGHT.txt SOURCE.txt THIRD-PARTY-NOTICES.txt; do \
      [ -s "/usr/share/licenses/palmi/$file" ] || { echo "image : /usr/share/licenses/palmi/$file absent ou vide" >&2; exit 1; }; \
    done; \
    grep -q 'GNU AFFERO GENERAL PUBLIC LICENSE' /usr/share/licenses/palmi/LICENSE; \
    grep -q 'SANS AUCUNE GARANTIE' /usr/share/licenses/palmi/COPYRIGHT.txt; \
    ! grep -qF '<version>' /usr/share/licenses/palmi/SOURCE.txt; \
    grep -q 'Commit construit' /usr/share/licenses/palmi/SOURCE.txt; \
    grep -q 'Built commit' /usr/share/licenses/palmi/SOURCE.txt
# Chaque reverse_proxy (/mcp et /api/v1 vers rmm-server:8080, le reste vers console:3000) a un keepalive
# amont explicite (trois `idle_timeout` dans la configuration adaptée), sous le délai d'inactivité de l'amont : valeurs
# vérifiées par apps/console/tests/unit/caddyfile-keepalive.spec.ts, à chaque `seve test`.
RUN set -eu; \
    RMM_CONSOLE_HOST=console.example.com RMM_AGENTS_HOST=agents.example.com \
    RMM_PROXY_ALLOWED_IPS="203.0.113.0/24 2001:db8::/32" \
      caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile; \
    RMM_CONSOLE_HOST=console.rmm.localhost RMM_AGENTS_HOST=agents.rmm.localhost \
    RMM_PROXY_ALLOWED_IPS="0.0.0.0/0 ::/0" \
      caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile; \
    RMM_CONSOLE_HOST=console.example.com RMM_AGENTS_HOST=agents.example.com \
    RMM_PROXY_ALLOWED_IPS="0.0.0.0/0 ::/0" \
      caddy adapt --config /etc/caddy/Caddyfile --adapter caddyfile --pretty > /tmp/caddy.json; \
    grep -q '"layer4"' /tmp/caddy.json; \
    grep -q 'tcp/rmm-server:8443' /tmp/caddy.json; \
    grep -q '"proxy_protocol": "v2"' /tmp/caddy.json; \
    [ "$(grep -c '"idle_timeout"' /tmp/caddy.json)" = 3 ] \
      || { echo "keepalive amont absent d'un reverse_proxy" >&2; exit 1; }; \
    echo ok > /caddy-ok
# Comportement réel du Caddyfile sur 127.0.0.1 (passage TCP des agents, routes, X-Forwarded-For, liste
# d'IP) : voir test-proxy.sh. openssl et curl ne servent qu'à cet essai (pas dans l'image publiée).
RUN apk add --no-cache openssl curl
COPY caddy/test-proxy.sh /usr/local/bin/test-proxy.sh
RUN sh /usr/local/bin/test-proxy.sh

# docker-compose.yml (et la surcharge locale) avec .env.example : syntaxe, interpolation, références.
FROM --platform=$BUILDPLATFORM docker:29.10.1-cli@sha256:4e60c31615e83523afbb59773b25d055c0da9edcd5f80a4c6a6eebad49de1a25 AS check-compose
WORKDIR /repo/deploy/compose
COPY . ./
# Contextes de construction référencés par docker-compose.yml (vides ici : seule la syntaxe compte).
RUN mkdir -p /repo/build/server /repo/build/console \
 && touch /repo/build/server/Dockerfile /repo/build/console/Dockerfile
# Secrets vides des modèles remplacés par des valeurs factices (les `${…:?}` refusent une valeur vide).
RUN set -eu; \
    docker compose version; \
    fill() { sed -E 's/^(POSTGRES_SUPERUSER_PASSWORD|RMM_DB_PASSWORD|RMM_DB_SERVER_PASSWORD|RMM_DB_CONSOLE_DATA_PASSWORD|BETTER_AUTH_SECRET|RMM_SEED_PASSWORD)=$/\1=valeur-factice-de-verification-0000000000000000/' "$1" > .env; }; \
    fill .env.example; \
    docker compose -f docker-compose.yml config --quiet; \
    docker compose -f docker-compose.yml config --services | sort | tee /tmp/services; \
    for service in caddy console console-migrate db db-roles rmm-server; do \
      grep -qx "$service" /tmp/services || { echo "service manquant : $service" >&2; exit 1; }; \
    done; \
    docker compose -f docker-compose.yml --profile admin config --services | grep -qx console-admin; \
    docker compose -f docker-compose.yml --profile admin config | grep -q 'target: /amorcage$'; \
    if docker compose -f docker-compose.yml --profile admin config | grep -A3 'target: /amorcage$' \
      | grep -q 'create_host_path: true'; then \
      echo "console-admin : ./amorcage serait créé à root par Docker s'il manque" >&2; exit 1; \
    fi; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_TRUSTED_PROXIES: 172.30.0.10/32,fd72:6d6d:0:0::10/128$'; \
    docker compose -f docker-compose.yml config | grep -q 'enable_ipv6: true' \
      && docker compose -f docker-compose.yml config | grep -q 'subnet: fd72:6d6d:0:0::/64$' \
      && docker compose -f docker-compose.yml config | grep -q 'ipv6_address: fd72:6d6d:0:0::10$' \
      || { echo "réseau rmm : double pile attendue, adresse IPv6 fixe de Caddy (issue #9)" >&2; exit 1; }; \
    RMM_NETWORK_PREFIX_V6=fd12:3456:789a:1 docker compose -f docker-compose.yml config \
      | grep -q 'RMM_TRUSTED_PROXIES: 172.30.0.10/32,fd12:3456:789a:1::10/128$'; \
    RMM_HTTP_PORT=0.0.0.0:80 RMM_HTTPS_PORT=0.0.0.0:443 docker compose -f docker-compose.yml config \
      | grep -c 'host_ip: 0.0.0.0$' | grep -qx 2 \
      || { echo "repli IPv4 seul (RMM_HTTP_PORT=0.0.0.0:80) : publication sur 0.0.0.0 attendue" >&2; exit 1; }; \
    docker compose -f docker-compose.yml -f docker-compose.ipv4.yml config > /tmp/ipv4.yml; \
    if grep -nE 'enable_ipv6: true|ipv6_address|subnet: fd' /tmp/ipv4.yml >&2; then \
      echo "repli réseau IPv4 seul (docker-compose.ipv4.yml) : il reste de l'IPv6 (lignes ci-dessus)" >&2; exit 1; \
    fi; \
    grep -c 'host_ip: 0.0.0.0$' /tmp/ipv4.yml | grep -qx 2 \
      && grep -q 'subnet: 172.30.0.0/24$' /tmp/ipv4.yml \
      && grep -q 'ipv4_address: 172.30.0.10$' /tmp/ipv4.yml \
      || { echo "repli réseau IPv4 seul : publication 0.0.0.0 et réseau IPv4 attendus" >&2; exit 1; }; \
    COMPOSE_FILE=docker-compose.yml:docker-compose.ipv4.yml docker compose config | grep -c 'host_ip: 0.0.0.0$' | grep -qx 2; \
    docker compose -f docker-compose.yml config | grep -q 'DATABASE_URL: postgres://rmm_server:' \
      || { echo "rmm-server doit se connecter avec le rôle rmm_server (issue #22)" >&2; exit 1; }; \
    if docker compose -f docker-compose.yml config | grep -q 'published: "8443"'; then \
      echo "la production ne doit publier que 80 et 443" >&2; exit 1; \
    fi; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_PACKAGES_DIR: /var/lib/rmm-packages$'; \
    docker compose -f docker-compose.yml config | grep -A2 'source: packages-data$' \
      | grep -q 'target: /var/lib/rmm-packages$' \
      || { echo "dépôt de paquets : volume packages-data absent de RMM_PACKAGES_DIR" >&2; exit 1; }; \
    docker compose -f docker-compose.yml config | grep -A2 'source: server-data$' \
      | grep -q 'target: /var/lib/rmm-server$'; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_CONSOLE_JWKS_URL: http://console:3000/api/auth/jwks'; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_JWT_ISSUER: https://console.example.com$'; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_AGENT_PUBLIC_URL: wss://agents.example.com/agent'; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_CONSOLE_HOST: console.example.com$'; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_AGENTS_HOST: agents.example.com$'; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_AGENT_TLS_HOSTNAMES: agents.example.com$'; \
    RMM_CONSOLE_HOST=rmm.example.org RMM_AGENTS_HOST=rmm-agents.example.org docker compose -f docker-compose.yml config > /tmp/noms.yml; \
    for line in 'RMM_CONSOLE_HOST: rmm.example.org' 'RMM_AGENTS_HOST: rmm-agents.example.org' \
      'BETTER_AUTH_URL: https://rmm.example.org' 'RMM_JWT_ISSUER: https://rmm.example.org' \
      'RMM_AGENT_PUBLIC_URL: wss://rmm-agents.example.org/agent' 'RMM_AGENT_TLS_HOSTNAMES: rmm-agents.example.org'; do \
      grep -q "$line\$" /tmp/noms.yml || { echo "noms d'hôte libres (#209) : « $line » attendu" >&2; exit 1; }; \
    done; \
    if grep -nE '(console|agents)\.example\.com' /tmp/noms.yml >&2; then \
      echo "noms d'hôte libres (#209) : un nom par défaut reste (lignes ci-dessus)" >&2; exit 1; \
    fi; \
    docker compose -f docker-compose.yml config | grep -q 'RMM_CONSOLE_ALLOWED_CIDRS: ""'; \
    RMM_CONSOLE_ALLOWED_CIDRS="203.0.113.0/24 2001:db8::/32" docker compose -f docker-compose.yml config \
      | grep -q 'RMM_CONSOLE_ALLOWED_CIDRS: 203.0.113.0/24 2001:db8::/32 172.30.0.30/32 fd72:6d6d:0:0::30/128$'; \
    RMM_CONSOLE_ALLOWED_CIDRS="203.0.113.0/24 2001:db8::/32" docker compose -f docker-compose.yml config \
      | grep -q 'RMM_PROXY_ALLOWED_IPS: 203.0.113.0/24 2001:db8::/32$'; \
    fill .env.local.example; \
    docker compose -f docker-compose.yml -f docker-compose.local.yml --profile seed config --quiet; \
    docker compose -f docker-compose.yml -f docker-compose.local.yml --profile seed config --services | grep -qx console-seed; \
    rm .env; \
    echo ok > /compose-ok

# Rôles PostgreSQL (issue #22) sur un vrai serveur, celui de l'image du compose : test-roles.sh.
FROM postgres:17.12-trixie@sha256:97fb53376be3e4fb1a8a61421daa69dcc3bf2fa39bda3259f5245f9a455af1a9 AS check-roles
COPY postgres/ /roles/
RUN sh /roles/test-roles.sh && echo ok > /roles-ok

FROM scratch AS check
COPY --from=check-caddy /caddy-ok /
COPY --from=check-compose /compose-ok /
COPY --from=check-roles /roles-ok /

# Image par défaut (dernière étape) : Caddy avec layer4.
FROM runtime
