#!/bin/sh
# Essai de comportement du Caddyfile (cible `check` du Dockerfile de Caddy), sans Docker ni réseau
# extérieur : le Caddy de l'image tourne sur 127.0.0.1 avec le VRAI Caddyfile, devant des services
# simulés (un serveur TLS « rmm-server » sur 8443, un second Caddy qui joue la console sur 3000 et
# l'écouteur opérateur sur 8080). Noms en *.localhost : certificat de l'autorité interne, pas d'ACME.
#
# Vérifie (CDC §7.6, S3, S14) :
#   1. agents.<domaine> : passage TCP SANS terminaison, le client voit le certificat du serveur simulé ;
#      chaque connexion arrive au serveur précédée d'un en-tête PROXY v2 (#33, ADR 0030) : le faux
#      rmm-server n'accepte que les connexions qui commencent par sa signature ;
#   2. console.<domaine> : / va à la console, /api/v1 à l'écouteur opérateur ;
#   3. X-Forwarded-For est POSÉ par le proxy (la valeur envoyée par le client est écrasée) ;
#   4. liste d'IP de l'instance : une adresse hors liste reçoit 403 sur la console, /api/v1 compris,
#      et reste admise sur agents.<domaine> ;
#   5. seuls le webhook Stripe, le serveur MCP (/mcp, vers l'écouteur opérateur) et les points OAuth
#      appelés par les serveurs des clients MCP (chemins exacts ou préfixes .well-known) échappent à la
#      liste de la console ; /login, /consent, authorize, consent et /api/v1 restent filtrés (ADR 0018) ;
#      MCP coupé (RMM_MCP_PUBLIC_PATHS vide), aucun de ces chemins n'échappe à la liste ;
#      la page publique de téléchargement Android (ADR 0027) échappe aussi à la liste, à ses formes
#      exactes près : /login, /api/v1/machines, /api/v1/download-page et les contournements restent 403 ;
#   6. le journal d'accès ne contient ni le jeton (`Sec-WebSocket-Protocol: rmm.bearer.<jwt>`,
#      `Authorization`), ni le cookie de session, ni les jetons portés par l'URI (réinitialisation,
#      vérification d'adresse, invitation, code OAuth, liens de la page de téléchargement Android) ou par
#      `Referer`, ni l'en-tête de réponse `Location` (redirection de réinitialisation qui porte
#      `?token=<jeton>`, issue #102), mais journalise bien la requête ;
set -eu

work=$(mktemp -d)
pids=""
cleanup() { for pid in $pids; do kill "$pid" 2>/dev/null || true; done; }
trap cleanup EXIT
fail() { echo "ÉCHEC : $*" >&2; exit 1; }

# Serveur TLS simulé de l'écouteur agents (certificat auto-signé reconnaissable), sur 8444 : le faux
# rmm-server de 8443 (Caddy des services simulés, ci-dessous) exige l'en-tête PROXY v2, le lit, puis
# relaie le TLS jusqu'ici.
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 1 \
  -subj "/CN=rmm-server-simule" -keyout "$work/agent.key" -out "$work/agent.crt" 2>/dev/null
expected=$(openssl x509 -in "$work/agent.crt" -noout -fingerprint -sha256)
openssl s_server -quiet -accept 127.0.0.1:8444 -cert "$work/agent.crt" -key "$work/agent.key" \
  -www >/dev/null 2>&1 &
pids="$pids $!"

# Console et écouteur opérateur simulés : ils renvoient ce qu'ils reçoivent.
# Faux écouteur agents sur 8443 : une connexion qui ne commence pas par la signature PROXY v2
# (matcher `proxy_protocol` de caddy-l4) ne correspond à aucune route et est fermée ; l'en-tête est
# ensuite analysé (gestionnaire `proxy_protocol`, venant de 127.0.0.1 seulement) avant le relais.
cat > "$work/backends" <<'EOF'
{
	admin off
	auto_https off
	layer4 {
		127.0.0.1:8443 {
			@proxied proxy_protocol
			route @proxied {
				proxy_protocol {
					allow 127.0.0.1/32
				}
				proxy 127.0.0.1:8444
			}
		}
	}
}
:3000 {
	# Comme Better Auth : le lien du courriel redirige vers la page avec le jeton en requête (#102).
	@reset path /api/auth/reset-password/*
	redir @reset "/reset-password?token={http.request.uri.path.3}" 302
	respond "console xff={http.request.header.X-Forwarded-For} path={http.request.uri.path}"
}
:8080 {
	respond "operateur xff={http.request.header.X-Forwarded-For} path={http.request.uri.path}"
}
EOF
caddy run --config "$work/backends" --adapter caddyfile >"$work/backends.log" 2>&1 &
pids="$pids $!"

# Chemins exemptés quand le serveur MCP est servi (valeur posée par docker-compose.yml).
MCP_PATHS="/mcp /.well-known/oauth-protected-resource* /.well-known/oauth-authorization-server* /.well-known/openid-configuration* /api/auth/oauth2/register /api/auth/oauth2/token /api/auth/oauth2/revoke /api/auth/jwks"

start_proxy() {
  # $1 : liste d'IP de l'instance (séparées par des espaces) ; $2 : chemins MCP exemptés (vide : MCP coupé)
  RMM_MCP_PUBLIC_PATHS="${2-}" RMM_CONSOLE_HOST=console.rmm.localhost RMM_AGENTS_HOST=agents.rmm.localhost \
  RMM_SERVER_UPSTREAM=127.0.0.1 RMM_CONSOLE_UPSTREAM=127.0.0.1:3000 RMM_PROXY_ALLOWED_IPS="$1" \
    caddy run --config /etc/caddy/Caddyfile --adapter caddyfile >"$work/proxy.log" 2>&1 &
  proxy=$!
  pids="$pids $proxy"
  for _ in $(seq 1 60); do
    if curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null https://console.rmm.localhost/ 2>/dev/null; then
      return 0
    fi
    sleep 0.5
  done
  cat "$work/proxy.log" >&2
  fail "le proxy ne répond pas"
}
stop_proxy() { kill "$proxy"; wait "$proxy" 2>/dev/null || true; }

get() {
  # $1 : chemin ; écrit « code corps »
  curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -H 'X-Forwarded-For: 198.51.100.66' \
    -w ' %{http_code}' "https://console.rmm.localhost$1"
}

# --- Liste ouverte ---------------------------------------------------------------------------------
start_proxy "0.0.0.0/0 ::/0" "$MCP_PATHS"

seen=$(openssl s_client -connect 127.0.0.1:443 -servername agents.rmm.localhost </dev/null 2>/dev/null \
  | openssl x509 -noout -fingerprint -sha256)
[ "$seen" = "$expected" ] || fail "agents : certificat vu ($seen) au lieu de celui du serveur ($expected)"
# Témoin : sans en-tête PROXY (connexion directe au faux rmm-server), pas de TLS. La réussite
# ci-dessus prouve donc que Caddy a bien envoyé l'en-tête.
direct=$(openssl s_client -connect 127.0.0.1:8443 -servername agents.rmm.localhost </dev/null 2>/dev/null \
  | openssl x509 -noout -fingerprint -sha256 2>/dev/null || true)
[ -z "$direct" ] || fail "le faux rmm-server accepte une connexion sans en-tête PROXY : le témoin ne prouve rien"
echo "1. agents.rmm.localhost : passage TCP avec en-tête PROXY v2, certificat du serveur ($expected)"

console_cert=$(openssl s_client -connect 127.0.0.1:443 -servername console.rmm.localhost </dev/null 2>/dev/null \
  | openssl x509 -noout -fingerprint -sha256)
[ "$console_cert" != "$expected" ] || fail "console : le certificat du serveur agents est servi"

body=$(get /)
case "$body" in "console xff=127.0.0.1 path=/ 200") ;; *) fail "console / : « $body »" ;; esac
body=$(get /api/v1/machines)
case "$body" in "operateur xff=127.0.0.1 path=/api/v1/machines 200") ;; *) fail "console /api/v1 : « $body »" ;; esac
body=$(get /api/v1)
case "$body" in "operateur xff=127.0.0.1 path=/api/v1 200") ;; *) fail "console /api/v1 (exact) : « $body »" ;; esac
body=$(get /api/v10)
case "$body" in "console "*) ;; *) fail "/api/v10 ne doit pas aller à l'écouteur opérateur : « $body »" ;; esac

# En-têtes de sécurité (issue #23) : posés sur la console ET sur l'API, en un seul exemplaire.
for path in / /login /api/v1/machines; do
  headers=$(curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null -D - "https://console.rmm.localhost$path" | tr -d '\r')
  for expected_header in 'strict-transport-security: max-age=31536000' 'x-frame-options: DENY' \
    "content-security-policy: frame-ancestors 'none'; object-src 'none'; base-uri 'self'" \
    'x-content-type-options: nosniff' 'referrer-policy: strict-origin-when-cross-origin'; do
    count=$(printf '%s\n' "$headers" | grep -ciF "$expected_header" || true)
    [ "$count" = 1 ] || fail "$path : en-tête « $expected_header » vu $count fois"
  done
done
echo "   en-têtes de sécurité posés sur la console et l'API (HSTS, cadre interdit, nosniff, Referrer-Policy)"
body=$(get /mcp)
case "$body" in "operateur xff=127.0.0.1 path=/mcp 200") ;; *) fail "console /mcp : « $body »" ;; esac
for path in /mcpx /mcp/x; do
  body=$(get "$path")
  case "$body" in "console "*) ;; *) fail "$path ne doit pas aller à l'écouteur opérateur : « $body »" ;; esac
done
echo "2-3. console : routes console et /api/v1, X-Forwarded-For posé par le proxy (valeur du client écrasée)"

secret="jeton-temoin-$(openssl rand -hex 8)"
for path in /api/v1/relay/journal-sans-secret /journal-sans-secret; do
  curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null \
    -H "Sec-WebSocket-Protocol: rmm.bearer.$secret" -H "Authorization: Bearer $secret" \
    -H "Cookie: better-auth.session_token=$secret" "https://console.rmm.localhost$path"
done
# Jetons dans l'URI (réinitialisation, vérification d'adresse, invitation) et dans Referer.
for path in "/api/auth/reset-password/$secret?callbackURL=%2Freset-password" \
  "/reset-password?token=$secret" "/api/auth/verify-email?token=$secret&callbackURL=%2F" \
  "/invitation/$secret" "/api/auth/RESET%2Dpassword/$secret" "/api/console/invitations/$secret?k=$secret" \
  "/api/auth/oauth2/callback?code=$secret" "/d/$secret" "/api/v1/download-pages/$secret/link" \
  "/api/v1/agent-downloads/rmm_apk_$secret"; do
  curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null \
    -H "Referer: https://console.rmm.localhost/reset-password?token=$secret" \
    "https://console.rmm.localhost$path"
done
sleep 1
grep -q 'journal-sans-secret' "$work/proxy.log" || { cat "$work/proxy.log" >&2; fail "journal d'accès : requête témoin absente"; }
# Début de chaque URI journalisée (sans `&`, que l'encodeur JSON pourrait échapper).
for masked in '"uri":"/api/auth/reset-password/REDACTED?callbackURL=%2Freset-password"' \
  '"uri":"/reset-password?token=REDACTED"' '"uri":"/api/auth/verify-email?token=REDACTED' \
  '"uri":"/invitation/REDACTED"' '"uri":"/api/auth/RESET%2Dpassword/REDACTED"' \
  '"uri":"/api/console/invitations/REDACTED?k=REDACTED"' '"uri":"/api/auth/oauth2/callback?code=REDACTED"' \
  '"uri":"/d/REDACTED"' '"uri":"/api/v1/download-pages/REDACTED/link"' \
  '"uri":"/api/v1/agent-downloads/rmm_apk_REDACTED"'; do
  grep -qF "$masked" "$work/proxy.log" \
    || { cat "$work/proxy.log" >&2; fail "journal d'accès : URI masquée attendue $masked"; }
done
# La redirection de réinitialisation a bien eu lieu (sinon l'absence de Location ne prouverait rien).
grep '"uri":"/api/auth/reset-password/REDACTED' "$work/proxy.log" | grep -q '"status":302' \
  || { cat "$work/proxy.log" >&2; fail "journal d'accès : redirection de réinitialisation (302) absente"; }
if grep -q "$secret" "$work/proxy.log"; then
  grep "$secret" "$work/proxy.log" >&2
  fail "journal d'accès : le jeton ou le cookie apparaît en clair"
fi
echo "6. journal d'accès : requêtes journalisées sans Sec-WebSocket-Protocol, Authorization, Cookie,"
echo "   Referer, Location ni jeton dans l'URI (réinitialisation, vérification d'adresse, invitation,"
echo "   code OAuth, liens de la page de téléchargement Android)"
stop_proxy

# --- Liste qui exclut le client (127.0.0.1) -------------------------------------------------------
start_proxy "203.0.113.0/24 2001:db8::/32" "$MCP_PATHS"
for path in / /api/v1/machines; do
  code=$(curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -H 'X-Forwarded-For: 203.0.113.5' \
    -o /dev/null -w '%{http_code}' "https://console.rmm.localhost$path")
  [ "$code" = 403 ] || fail "hors liste, $path : code $code au lieu de 403 (X-Forwarded-For forgé accepté ?)"
done
seen=$(openssl s_client -connect 127.0.0.1:443 -servername agents.rmm.localhost </dev/null 2>/dev/null \
  | openssl x509 -noout -fingerprint -sha256)
[ "$seen" = "$expected" ] || fail "agents doit rester ouvert hors liste"
echo "4. hors liste : 403 sur la console (/ et /api/v1, en-tête forgé ignoré), agents toujours ouvert"
body=$(get /api/auth/stripe/webhook)
case "$body" in "console xff=127.0.0.1 path=/api/auth/stripe/webhook 200") ;; *) fail "webhook Stripe hors liste : « $body »" ;; esac
for path in /api/auth/stripe/webhook/x /api/auth/stripe /api/auth/get-session; do
  code=$(curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null -w '%{http_code}' "https://console.rmm.localhost$path")
  [ "$code" = 403 ] || fail "hors liste, $path : code $code au lieu de 403 (exemption du webhook trop large)"
done
echo "5. hors liste : seul /api/auth/stripe/webhook (chemin exact) atteint la console"
body=$(get /mcp)
case "$body" in "operateur xff=127.0.0.1 path=/mcp 200") ;; *) fail "/mcp hors liste : « $body »" ;; esac
for path in /.well-known/oauth-protected-resource/mcp /.well-known/oauth-protected-resource \
  /.well-known/oauth-authorization-server/api/auth /.well-known/openid-configuration \
  /api/auth/oauth2/register /api/auth/oauth2/token /api/auth/oauth2/revoke /api/auth/jwks; do
  body=$(get "$path")
  case "$body" in "console xff=127.0.0.1 path=$path 200") ;; *) fail "$path hors liste : « $body »" ;; esac
done
for path in /login /consent /api/auth/oauth2/authorize /api/auth/oauth2/consent /api/auth/oauth2/token/x \
  /api/auth/oauth2/tokenx /api/v1/machines /mcp/x /.well-known/autre; do
  code=$(curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null -w '%{http_code}' "https://console.rmm.localhost$path")
  [ "$code" = 403 ] || fail "hors liste, $path : code $code au lieu de 403 (exemption MCP trop large)"
done
echo "5 bis. hors liste : /mcp (écouteur opérateur) et les points OAuth des clients MCP passent ;"
echo "       /login, /consent, authorize, consent et /api/v1 restent refusés"
download_page_open() {
  # Page publique de téléchargement Android (ADR 0027) : page, appels publics (écouteur opérateur),
  # lien de 10 minutes et fichiers de l'interface atteignent leur service hors liste.
  # Signe des courriels (#138) : le PNG exact, chargé par le proxy d'images du webmail.
  for path in "/d/$SLUG" /favicon.svg /favicon.ico /apple-touch-icon.png /brand/PALMI_logo_couleur.svg /_nuxt/entry.js /_nuxt/builds/latest.json /fonts/Geist-400.woff2 \
    /api/_nuxt_icon/material-symbols.json /email/rmm-hub.png; do
    body=$(get "$path")
    case "$body" in "console xff=127.0.0.1 path=$path 200") ;; *) fail "$path hors liste : « $body »" ;; esac
  done
  for path in "/api/v1/download-pages/$SLUG" "/api/v1/download-pages/$SLUG/link" "/api/v1/agent-downloads/$APK"; do
    body=$(get "$path")
    case "$body" in "operateur xff=127.0.0.1 path=$path 200") ;; *) fail "$path hors liste : « $body »" ;; esac
  done
  code=$(curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null -w '%{http_code}' -X POST \
    "https://console.rmm.localhost/api/v1/download-pages/$SLUG/link")
  [ "$code" = 200 ] || fail "POST /api/v1/download-pages/<identifiant>/link hors liste : code $code"
  # Voisins et contournements (`..`, `//`, encodage) : refusés. `--path-as-is` : curl envoie `..` tel quel.
  for path in /login / /api/v1/machines /api/v1/download-page /api/v1/download-page/regenerate \
    /api/v1/download-pages "/api/v1/download-pages/$SLUG/x" "/api/v1/download-pages/${SLUG}A" \
    "/api/v1/download-pages/x$SLUG" "/api/v1/agent-downloads/x$APK" "/api/v1/agent-downloads/rmm_pkg_$TAIL" \
    "/d/$SLUG/x" "/D/$SLUG" "/d/x$SLUG" /d/ /api/auth/get-session /favicon.svgx /_nuxtx/a.js /brandx/a.svg /brand/../login \
    "/d/$SLUG/../../login" "/d/$SLUG/..%2F..%2Fapi%2Fv1%2Fmachines" "/api/v1/download-pages/$SLUG/../../machines" \
    /_nuxt/../api/v1/machines /_nuxt/..%2Flogin /fonts/%2e%2e/api/v1/machines "//_nuxt/../login" \
    "/api/v1/agent-downloads/$APK/../../machines" /email/ /email/autre.png /email/rmm-hub.pngx \
    /email/rmm-hub.png/x /email/../login /email/%2e%2e/api/v1/machines; do
    code=$(curl -sk --path-as-is --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null -w '%{http_code}' \
      "https://console.rmm.localhost$path")
    [ "$code" = 403 ] || fail "hors liste, $path : code $code au lieu de 403 (exemption de la page de téléchargement trop large)"
  done
}
TAIL=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-_Z
SLUG=AbCdEfGhIjKlMnOpQrStUvWxYz012-_9
APK=rmm_apk_$TAIL
download_page_open
echo "5 quater. hors liste : la page de téléchargement Android (/d/<identifiant>, ses appels, le lien"
echo "          rmm_apk_… et les fichiers de l'interface) passe ; voisins et contournements refusés"
stop_proxy

# --- MCP coupé : aucune exemption MCP/OAuth ---------------------------------------------------------
# `/.rmm-mcp-coupe` n'est pas testé : chemin factice qui garde le matcher non vide, exempté par
# construction (il ne correspond à aucune route de la console).
start_proxy "203.0.113.0/24 2001:db8::/32" ""
for path in /mcp /.well-known/oauth-protected-resource/mcp /.well-known/oauth-authorization-server/api/auth \
  /.well-known/openid-configuration /api/auth/oauth2/register /api/auth/oauth2/token \
  /api/auth/oauth2/revoke /api/auth/jwks; do
  code=$(curl -sk --resolve console.rmm.localhost:443:127.0.0.1 -o /dev/null -w '%{http_code}' "https://console.rmm.localhost$path")
  [ "$code" = 403 ] || fail "MCP coupé, hors liste, $path : code $code au lieu de 403"
done
body=$(get /api/auth/stripe/webhook)
case "$body" in "console xff=127.0.0.1 path=/api/auth/stripe/webhook 200") ;; *) fail "webhook Stripe, MCP coupé : « $body »" ;; esac
download_page_open
echo "5 ter. MCP coupé : /mcp et les points OAuth des clients MCP sont refusés hors liste ; la page de"
echo "       téléchargement Android reste ouverte"
stop_proxy

echo "Caddyfile : comportement OK"
