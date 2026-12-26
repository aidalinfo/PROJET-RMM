# Périmètre candidat, inventaire du produit et applicabilité du référentiel

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-PER-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | **Proposition partiellement arbitrée.** Choix retenus par délégation, réponses marquées « réponse de l'agent local, pas un accord humain » (§6) : D-01 option A, D-03 Windows x86_64 seul, D-05 auto-hébergement seul, D-06 accès dédié au dépôt privé. D-02 traité par #65. Réserve ouverte : D-04 (nom commercial et parties). Aucun avis du CESTI ni du CCN n'est obtenu |
| Actualisation | L'inventaire décrit le commit de base. `main` a évolué depuis (par exemple signature de l'agent Windows, ADR 0032) : l'inventaire sera revu sur le tag candidat |
| Base de lecture | Version déclarée 0.9.0, commit `1bdb78cfc7ba27d708d3f8c014b803f89af57077` |
| Chantier | [#62 — DOS-01](https://github.com/pulsemyit/Palmi/issues/62), épopée [#61](https://github.com/pulsemyit/Palmi/issues/61) |
| Méthode | Lecture statique du dépôt ; aucun binaire construit, aucun test exécuté pour ce document |

Ce document complète la [cible](02-cible-de-securite.md), l'[architecture](03-architecture-et-flux.md) et la
[fiche administrative](12-dossier-administratif.md). Il ne les remplace pas. Il recense **tout ce que le
dépôt livre ou expose**, pour qu'une décision de périmètre porte sur une liste fermée, puis il présente les
options de périmètre, les décisions qui reviennent à l'éditeur et les questions à poser au laboratoire.

Règles de lecture :

- « Proposé » signifie « proposition de préparation ». Rien dans ce document n'est une décision.
- Une fonction **désactivée** n'est pas réputée **absente**. Chaque ligne d'inventaire indique ce qui reste
  monté ou joignable quand la fonction est coupée.
- Les références `fichier:ligne` portent sur le commit de base. Une ligne marquée « non déterminé » n'a pas
  pu être établie par lecture et ne reçoit pas de valeur supposée.

## 1. Inventaire des composants livrés

Le dépôt produit les artefacts suivants. La colonne « Profil proposé » reprend la proposition de la
[cible §1.1](02-cible-de-securite.md) ; elle reste à trancher (§6).

| ID | Composant | Artefact et cibles | Construction / publication | Privilèges à l'exécution | Profil proposé |
| --- | --- | --- | --- | --- | --- |
| C-01 | Console Nuxt 4 / Nitro / Better Auth | Image `rmm-console`, amd64 et arm64 | `build/console/Dockerfile` (base `node:24.24.0-trixie-slim`, finale `distroless/nodejs24-debian13:nonroot`, par empreinte) ; `nuxt build` sans réseau (`:42`) | Utilisateur 65532 (`:76`) | Inclus |
| C-02 | Serveur Rust `rmm-server` (gateway, API, relais, planificateur dans **un seul processus**) | Image `rmm-server`, amd64 et arm64 | `build/server/Dockerfile` (finale `distroless/cc-debian13:nonroot`) ; `crates/server/src/lib.rs:121-327` | Utilisateur 65532 (`build/server/Dockerfile:94`) | Inclus |
| C-03 | Proxy Caddy 2.11.9 + module `caddy-l4` v0.1.3 | Image `rmm-caddy` | `deploy/compose/caddy/Dockerfile:16-31` (xcaddy, modules Go téléchargés au build) | root dans le conteneur (`docs/exploitation/installation.md:92`) | Dans l'inventaire ; frontière à décider (Q-04) |
| C-04 | PostgreSQL 17.12 | Image publique épinglée par empreinte | `deploy/compose/docker-compose.yml:21` | Compte de l'image ; rôle applicatif `rmm` unique et propriétaire de la base (`postgres/10-rmm-role.sh:9-13`, #22) | Dans l'inventaire ; frontière à décider (Q-04) |
| C-05 | Pile Compose, amorçage, secrets | `docker-compose.yml`, `amorcage.example.yml`, `generate-secrets.sh`, `.env.example` | Dépôt | Exploitant | Inclus (configuration évaluée) |
| C-06 | CLI d'administration de la console (`console-admin`) | Même image que C-01, profil Compose `admin` | `docker-compose.yml:121-151` | Utilisateur de l'exploitant (`:117`) | Inclus |
| C-07 | Sous-commandes de `rmm-server` : `cert-fingerprint`, `transfer-machine`, `record-backup` | Binaire C-02 | `crates/server/src/main.rs:23-176` | Exploitant (accès direct à la base) | Inclus |
| C-08 | Scripts de sauvegarde et de restauration | `deploy/backup/*.sh` (age, signature `ssh-keygen -Y`) | Dépôt | Exploitant | Inclus |
| C-09 | Agent Windows | `rmm-agent.exe`, **x86_64 et aarch64** ; le binaire est son propre installeur | `.seve/workflows/agent-windows.yml`, `build/agent-windows/Dockerfile` ; **non signé** (`SIGN_COMMAND` vide) | Service `LocalSystem` + gardien `rmm-agent-recovery` + assistants de session (`crates/agent-windows/src/service/mod.rs:33-44`) | x86_64 inclus ; aarch64 à décider (D-03) |
| C-10 | Agent Linux | Binaire x86_64 / aarch64, paquets `.deb` et `.rpm` | `agent-linux.yml`, `build/agent-linux/` ; non signé | systemd en root ; assistants sous le compte de session | Variante (D-01) |
| C-11 | Agent macOS | Binaire universel, archive `.tar.gz` + `install.sh` | `agent-macos.yml` ; signé par certificat **interne** si les secrets sont présents, jamais notarisé (ADR 0017) | launchd en root ; assistants par `launchctl asuser` | Variante (D-01) |
| C-12 | Agent Android, voie « serveur » | APK `fr.pulsemyit.rmm`, arm64-v8a / x86_64 | `agent-android.yml` ; signé RSA 4096 (clé de production) | Application (UID dédié), service de premier plan, AccessibilityService | Variante (D-01) |
| C-13 | Agent Android, voie Google Play | AAB, sans auto-mise à jour (`crates/agent-android/src/runtime.rs:71-100`) | Téléversement manuel dans la Play Console | Idem C-12 | Variante (D-01) |
| C-14 | Binaire Windows **de recette** (feature `recette`) | `rmm-agent.exe` de recette | `agent-windows-recette.yml` ; jamais publié, absence vérifiée au build livré (`agent-windows.yml:49-52`) | — | Exclu, à justifier par cette vérification |
| C-15 | Outils de publication | `tools/release/publish-agents.mjs`, `version.mjs` | Lancés à la main par l'administrateur de l'instance | Jeton d'administrateur de l'instance | Inclus comme interface de livraison (T-05) |
| C-16 | Documentation d'aide embarquée | `packages/user-docs` (servie par C-01) | Dépôt | — | Inclus |
| C-17 | Page vitrine `apps/landing` | Page statique | **Non livrée** avec le produit (absente de l'image C-01 et du Compose) ; hébergement non déterminé | — | Hors produit, à déclarer comme tel |

Bibliothèques internes : `crates/protocol`, `crates/desktop` (bibliothèque de capture liée dans les quatre
agents **et** dans le serveur, sans binaire propre), `packages/api-client` (embarqué dans le bundle navigateur).
`packages/shared` n'est importé nulle part ; `packages/better-auth-fixture` sert aux tests.

## 2. Variantes et options, et ce qui reste exposé quand elles sont coupées

Cette section prépare la décision D-02 et le chantier [#65](https://github.com/pulsemyit/Palmi/issues/65). Le détail des interfaces et des commandes d'activation de chaque variante candidate à l'exclusion est tenu par le document 17 de #65, à relier ici dès son intégration.

| ID | Option | Interrupteur et défaut | Ce qui **reste monté** quand l'option est coupée | Suivi |
| --- | --- | --- | --- | --- |
| V-01 | Serveur MCP (`/mcp`, outils de lecture) | `RMM_MCP_RESOURCE` absent par défaut → `/mcp` non monté (`crates/server/src/lib.rs:111-114`) | **Serveur d'autorisation OAuth de la console, toujours monté** : `oauthProvider` est déclaré sans condition (`apps/console/server/lib/auth.ts:590-619`), avec inscription dynamique **non authentifiée** (`:599-600`) ; routes `/.well-known/oauth-*` et `openid-configuration*` (fichiers Nitro sans condition) ; `/api/console/mcp-consent`, `/api/console/mcp-clients`. Seules les exemptions de liste d'IP disparaissent (`mcp-oauth.ts:441-443`). Avec la liste d'IP par défaut `0.0.0.0/0 ::/0`, ces routes restent joignables d'Internet. | [#56](https://github.com/pulsemyit/Palmi/issues/56) |
| V-02 | Actions IA (`rmm:actions`, `execution_propose`…) | Réglage par organisation `actions_enabled`, désactivé par défaut (migration `0016`) | `/mcp` et les routes `/api/v1/ai-actions*` restent montés quand le MCP est actif ; refus par appel d'outil, audité | [#49](https://github.com/pulsemyit/Palmi/issues/49), [#66](https://github.com/pulsemyit/Palmi/issues/66) |
| V-03 | Dépannage visuel IA (`desktop_*`) | Réglage par organisation `desktop_enabled`, désactivé par défaut | Idem V-02 ; un décodeur OpenH264 (C++) tourne dans le serveur pour le spectateur IA (`crates/server-relay/src/lib.rs:32-35`, `Cargo.toml:16-21`) **que l'option soit utilisée ou non** | [#49](https://github.com/pulsemyit/Palmi/issues/49) |
| V-04 | Facturation Stripe | Trois variables, toutes ou aucune ; partielles = refus de démarrer (`apps/console/server/lib/config.ts:142,204-214`) | Sans Stripe, les routes répondent 404 (`tests/integration/billing.spec.ts:615-630`) mais le chemin `/api/auth/stripe/webhook` reste **exempté des listes d'IP** dans Caddy (`Caddyfile:65`) et dans la console (`00.ip-filter.ts:21-23`) | — |
| V-05 | Feedback Hub (script tiers) | Variables `NUXT_PUBLIC_FEEDBACK_*` vides par défaut → aucun script (`app/utils/feedback.ts:88-113`) | Rien côté serveur. Configuré, le script est chargé sur **toutes** les pages, publiques comprises (`app/plugins/feedback.client.ts:24-43`) | — |
| V-06 | Page publique de téléchargement Android (ADR 0027) | Réglage par organisation, désactivé par défaut (migration `0021:14`) | Routes publiques `/api/v1/download-pages/{slug}[/link]`, `/api/v1/agent-downloads/{token}` et page `/d/{slug}` **toujours montées et exemptées des listes d'IP** (`Caddyfile:68`, `download-page-exemptions.ts:210-214`) ; 404 si la page est désactivée | #65 |
| V-07 | Agents Linux, macOS, Android | Aucun interrupteur serveur : le serveur accepte toute `OsFamily` (`crates/protocol/src/handshake.rs:134-141`) | Messages de bureau propres à Android (`MobileAction`, `TypeText`, `RequestAccessibility`) acceptés par le protocole ; publication de versions `Deb`, `Rpm`, APK possible | D-01 |
| V-08 | Fonctionnalités par organisation (ADR 0026) : bureau, terminal, scripts, fichiers, paquets, journaux | Toutes **activées** par défaut | Routes montées, refus `403 feature_disabled` audité ; sessions de relais fermées à la coupure. Effet sur un déploiement **déjà planifié** après coupure de `packages` : non déterminé | [#57](https://github.com/pulsemyit/Palmi/issues/57) |
| V-09 | Métriques Prometheus | `RMM_METRICS_LISTEN` : vide dans le binaire, **posé** par le Compose (`docker-compose.yml:83`) | Écouteur HTTP en clair sur le réseau interne | — |
| V-10 | Enregistrement des sessions terminal | Activé par défaut (migration `0017:10`) | Sans effet sur les routes ; données sensibles en base | [#51](https://github.com/pulsemyit/Palmi/issues/51) |
| V-11 | SMTP | Facultatif ; sans lui, invitations et réinitialisations ne partent pas (`mailer.ts:66-71`) | — | — |
| V-12 | Surcharge Compose locale et données de démonstration | `docker-compose.local.yml` (« JAMAIS en production »), profil `seed` | Publie 8443 et ajoute des noms de certificat locaux ; `db:seed` refusé en production (`scripts/seed.ts:85`) | Exclu, à vérifier sur la livraison |
| V-13 | Relais `/relay` et dépôt `/packages/` | Aucun interrupteur (`crates/server/src/lib.rs:147-157`) | Toujours montés sur l'écouteur agents | Inclus de fait |

**Constat de cadrage :** dans la configuration par défaut, couper V-01, V-04 et V-06 ne retire pas leurs
routes. La seule variable ne suffit donc pas à démontrer l'exclusion de ces options. C'est ce qui oblige à
trancher D-02 avant de proposer un profil au laboratoire.

## 3. Inventaire des interfaces

### 3.1 Interfaces réseau

| ID | Interface | Exposition (Compose de référence) | Authentification | Source |
| --- | --- | --- | --- | --- |
| I-01 | Caddy TCP 443, SNI `console.<domaine>` | Publiée sur l'hôte | Terminaison TLS par Caddy ; liste d'IP de l'instance `RMM_PROXY_ALLOWED_IPS` (défaut `0.0.0.0/0 ::/0`) | `Caddyfile:41-112`, `docker-compose.yml:210-220` |
| I-02 | Caddy TCP 443, SNI `agents.<domaine>` | Publiée ; passage TCP **sans terminaison** vers 8443 | Celle de I-08 | `Caddyfile:25-38` |
| I-03 | Caddy TCP 80 | Publiée | Comportement implicite de Caddy (ACME HTTP-01, redirection) ; rien n'est écrit dans le Caddyfile | `installation.md:105-107` |
| I-04 | Console Nitro TCP 3000 (HTTP clair) | Réseau Compose seulement | Session Better Auth | `build/console/Dockerfile:68-71` |
| I-05 | API opérateur Rust TCP 8080 (HTTP clair) | Réseau Compose seulement | JWT EdDSA de la console (300 s), puis organisation, rôle, liste d'IP d'organisation, fonctionnalité, capacité | `crates/server-api/src/auth.rs:239-287` |
| I-06 | `/mcp` sur 8080 | Si V-01 actif | Jeton OAuth (audience `RMM_MCP_RESOURCE`), plages `RMM_MCP_ALLOWED_CIDRS` ; **hors** listes d'IP d'instance et d'organisation ; depuis la 0.17.25, la liste d'IP de l'organisation s'applique aux seuls outils `desktop_*`, sauf `desktop_session_end` (`crates/server-api/src/mcp/desktop.rs`, `require_allowed_ip`) | `crates/server-api/src/mcp/mod.rs:130-209`, `crates/server-api/src/mcp/desktop.rs` |
| I-07 | Métriques TCP 9464 (HTTP clair) | Réseau Compose (V-09) | Aucune | `crates/server/src/telemetry.rs:23-48` |
| I-08 | Écouteur agents TCP 8443 (TLS 1.3, rustls + `ring`) | Derrière I-02 | Sans certificat client ; poignée de main applicative Ed25519 à 4 étapes liée à l'empreinte du certificat ; jeton d'enrôlement au premier contact | `crates/server-gateway/src/handshake.rs:77-170` |
| I-09 | PostgreSQL TCP 5432 | Réseau Compose ; **sans TLS** (`DATABASE_URL` sans `sslmode`) | Mot de passe ; rôle `rmm` commun à la console et au serveur | `docker-compose.yml:17` |
| I-10 | JWKS de la console vers le serveur | HTTP interne `http://console:3000/api/auth/jwks` | Aucune (clés publiques ; intégrité dépendante du réseau interne) | `docker-compose.yml:59` |
| I-11 | Sorties de la console | SMTP (V-11), Stripe (V-04), sonde TLS vers `caddy:443` (`rejectUnauthorized: false`, `instance-info.ts:98-125`) | — | — |
| I-12 | Sorties du serveur | JWKS seulement ; aucun autre appel sortant trouvé | — | `crates/server-auth/src/jwks.rs:43-140` |
| I-13 | Sorties des agents | Connexion sortante vers I-02 ; téléchargements sur le même certificat épinglé ; services du système (Windows Update, winget, apt/dnf) | — | `crates/agent/src/download.rs:1-14` |

### 3.2 Routes joignables sans authentification de session

Le reste des 107 opérations de l'API Rust exige un JWT (`packages/api-client/openapi.json`). Les routes
ci-dessous n'en exigent pas ; elles constituent la surface pré-authentification à présenter en entier.

| Service | Routes | Contrôle propre | Exemptée des listes d'IP ? |
| --- | --- | --- | --- |
| Console | `/api/auth/sign-in/email`, `/sign-up/email` (invitation exigée, `auth.ts:276-283`), `/request-password-reset`, `/reset-password*`, `/verify-email`, `/ok`, `/error`, `/jwks` | Limites Better Auth (100 req / 10 s, `auth.ts:61,458`) | `/jwks` : si V-01 actif |
| Console | `/api/auth/oauth2/register` (**anonyme**), `token`, `revoke`, `introspect`, `public-client*`, `/.well-known/*` | Inscription bornée par `RMM_MCP_REDIRECT_ORIGINS` (`mcp-oauth.ts:351-368`) ; 30 inscriptions/min | Si V-01 actif ; **montées même V-01 coupé** |
| Console | `/api/auth/stripe/webhook` | Signature Stripe ; 404 sans V-04 | **Toujours** |
| Console | `/api/console/invitations/:id` | Lien à capacité (`^[A-Za-z0-9_-]{8,64}$`) ; renvoie courriel invité, organisation, invitant, rôle | Non |
| Console | `/_nuxt/*`, `/fonts/*`, `/favicon.svg`, `/api/_nuxt_icon/*`, pages SPA publiques (`/login`, `/invitation/:id`, `/d/:slug`…) | — | **Toujours** (ressources statiques et `/d/`) |
| Serveur | `/healthz`, `/readyz` (8080) | — | Non publiées par Caddy (aucune route) |
| Serveur | `/api/v1/download-pages/{slug}`, `…/link` (mot de passe scrypt facultatif, 10 essais / 15 min), `/api/v1/agent-downloads/{token}` | Secret du lien | **Toujours** |
| Serveur (agents) | `/agent`, `/relay` (jeton de jambe 60 s), `/packages/{…}/{jeton}` (jeton 256 bits haché) | Cf. I-08 | Plan agent, sans liste d'IP |

Endpoints Better Auth montés sans configuration associée, dont la réponse **n'est pas déterminée** :
`/sign-in/social`, `/callback/:id` (aucun fournisseur social), `/two-factor/send-otp`, `/two-factor/verify-otp`
(aucun envoi d'OTP configuré). La liste complète des endpoints `/api/auth` est figée par le méta-test
`apps/console/tests/integration/c3-console.spec.ts:404-476`.

### 3.3 Interfaces locales des agents

| OS | Interfaces | Source |
| --- | --- | --- |
| Windows | Service SYSTEM ; assistant de bureau lancé avec un jeton SYSTEM dans la session console, deux tubes nommés réservés à SYSTEM ; assistant d'icône sous le jeton de l'utilisateur (tubes standard) ; répertoire `C:\ProgramData\rmm` (ACL SDDL SYSTEM + Administrateurs) ; graine Ed25519 sous **DPAPI de portée utilisateur** sous SYSTEM | `crates/agent-windows/src/desktop/native/service.rs:25-42`, `desktop/pipe.rs:1-6`, `sddl.rs:1-24`, `keystore.rs:8-10` |
| Linux / macOS | Service root ; assistants sous le compte de l'utilisateur de session (tubes standard) ; graine en clair, fichier 0600 dans un répertoire 0700 | `crates/agent/src/keystore.rs:59-67`, `crates/agent-macos/src/lib.rs:45-72` |
| Android | AccessibilityService, MediaProjection (accord par session), `BootReceiver`, `InstallReceiver` (voie serveur) ; Android Keystore volontairement non utilisé | `android/AndroidManifest.xml:85-123`, `crates/agent-android/src/runtime.rs:5-12` |

### 3.4 Opérations que le serveur peut ordonner à un agent

`RunCommand` (PowerShell, cmd, sh, bash ; contexte `system` ou `logged_on_user`), `CancelCommand`,
`InventoryRequest`, `EventLogQuery`, `ListWindowsUpdates`, `InstallWindowsUpdates`, `InstallPackage` (MSI,
EXE, winget, deb, rpm, pkg), `StartFileTransfer`, `FilesRequest` (lister, créer un répertoire, supprimer non
récursivement), `OpenChannel` / `CloseChannel` (terminal, bureau, fichiers), `UpdateAgent`
(`crates/protocol/src/messages.rs:21-66`). Le protocole ne contient **aucun** ordre de désinstallation, de
redémarrage, d'effacement ni de verrouillage.

## 4. Dépendances

### 4.1 Composants tiers exécutés

| Domaine | Composant | Remarque pour le périmètre |
| --- | --- | --- |
| Crypto et TLS (serveur, agents) | rustls 0.23.46 + **`ring` 0.17.14**, seul fournisseur (aucun aws-lc, openssl ni native-tls dans `Cargo.lock`) ; ed25519-dalek 3.0.0 ; sha2 ; scrypt 0.11.0 ; rcgen 0.13.2 | `ring` contient du C et de l'assembleur : seul code natif compilé dans les agents |
| JWT | Vérificateur **maison** EdDSA côté Rust (`crates/server-auth/src/verifier.rs`) ; `jose` 6.2.18 côté console | Construction à présenter dans le dossier cryptographique |
| Authentification | better-auth 1.7.28 et plugins `organization`, `admin`, `twoFactor`, `jwt`, `@better-auth/oauth-provider`, `@better-auth/stripe` | Code des bibliothèques non relu ici |
| Vidéo | OpenH264 0.9.10 (C++, décodeur côté serveur) ; Media Foundation du système (encodeur, agent Windows) | Brevets H.264 : `NOTICE:34-40` |
| Base | sqlx 0.8.6 ; `libsqlite3-sys`, `sqlx-mysql` et `quinn` présents dans `Cargo.lock` | Compilation effective dans `rmm-server` **non déterminée** (#74) |
| Socles | Node 24.24.0, distroless Debian 13, PostgreSQL 17.12, Caddy 2.11.9 + caddy-l4 0.1.3 | Images de base épinglées par empreinte |

### 4.2 Dépendances de construction et de distribution

Registres publics au build (crates.io, npm, proxy Go, Docker Hub, gcr.io, Debian, GitHub, dl.google.com,
ziglang.org) ; CRT et SDK Microsoft téléchargés par `xwin`, figés par version et
vérifiés contre le manifeste de Microsoft, sans empreinte propre au dépôt (`build/agent-windows/Dockerfile:43-61`) ; outils vérifiés par SHA-256 pour Zig, nfpm, rcodesign, JDK, NDK et
bundletool. Images publiées en artefacts Sève (archives OCI) et, pour l'instance de l'éditeur, dans un
registre privé. Agents publiés dans le catalogue de chaque instance par `publish-agents.mjs`. AAB sur
Google Play. Le détail relève de [#74](https://github.com/pulsemyit/Palmi/issues/74) et
[#75](https://github.com/pulsemyit/Palmi/issues/75).

### 4.3 Services externes

| Service | Statut | Désactivation |
| --- | --- | --- |
| DNS (2 noms) et ACME (Let's Encrypt ou ZeroSSL, défauts implicites de Caddy) | Requis avec un domaine public | Mode `*.localhost` uniquement |
| SMTP | Facultatif (V-11) | Variables vides |
| Stripe | Facultatif, destiné à l'hébergeur (V-04) | Variables vides ; exemption IP du webhook maintenue |
| Feedback Hub | Facultatif, SDK non libre chargé depuis une URL de l'exploitant (V-05) | Variables vides |
| Clients MCP tiers (claude.ai, claude.com, chatgpt.com par défaut) | Flux **entrant** si V-01 actif | `RMM_MCP_RESOURCE` absent, mais cf. V-01 |
| Google Fonts | Référencé par les trois modèles de courriel compilés (`server/lib/email/compiled.generated.ts:3`) ; chargé par le client de messagerie du destinataire | Aucun interrupteur |
| Appels vers une API d'IA, télémétrie | **Aucun trouvé** (recherche par motifs, pas une preuve exhaustive) ; télémétrie Nuxt et Better Auth désactivées | — |

## 5. Points nouveaux relevés pendant l'inventaire

Ces constats ne figurent pas, ou pas sous cette forme, dans les documents 00 à 15. Ils sont à rattacher aux
chantiers indiqués ; aucun n'est corrigé par ce document.

| ID | Constat | Preuve | Chantier proposé |
| --- | --- | --- | --- |
| N-01 | Aucun en-tête HSTS ni CSP global : le Caddyfile ne pose aucune directive `header` ; la console ne pose `X-Frame-Options` et `frame-ancestors` que sur `/consent` et `/login` | `Caddyfile` (aucune occurrence) ; `apps/console/nuxt.config.ts:76-80` ; `docs/exploitation/feedback.md:57-58` | #71 (guide d'installation) ou nouvelle issue |
| N-02 | Le produit porte deux noms : « PROJET-RMM, nom de code provisoire » et « Pulse RMM » (page vitrine, application Android) ; les identifiants techniques varient (`fr.aidalinfo.rmm-agent` sous macOS, `fr.pulsemyit.rmm` sous Android) | `README.md:3-5`, `apps/landing/index.html:16`, `crates/agent-macos/src/lib.rs:68-70` | D-04 |
| N-03 | Une instance est exploitée par l'éditeur (Kubernetes, Traefik, PostgreSQL managé, manifestes dans un dépôt d'infrastructure externe) et la page vitrine annonce une offre hébergée payante. Le profil proposé ne la couvre pas | `docs/exploitation/installation.md:146-155`, `release.md:72-76`, `apps/landing/index.html:737-750` | D-05 |
| N-04 | Le dépôt GitHub est **privé** tant que le projet n'est pas publié, alors que la piste de financement open source et l'accès du laboratoire supposent une visibilité à organiser. **Levé** : dépôt public constaté le 25 décembre 2026 | `docs/exploitation/installation.md:140` | D-06 |
| N-05 | Les sources se contredisent sur la signature de l'agent macOS aux tags : le workflow annonce « tag `v*` … NON signé », la documentation de release constate une signature interne aux tags v0.3.3 et v0.4.0. **Levé** le 24 décembre 2026 : signature interne constatée sur la 0.17.20 ; sans les secrets, le binaire est non signé et déclaré tel | [10](10-configuration-et-livraison.md) § 2.3 | #75 |
| N-06 | Le `README` présente le MCP « en lecture seule » alors que l'ADR 0022 et le code ajoutent des actions et le dépannage visuel | `README.md:41-42` ; `crates/server-api/src/mcp/tools.rs:493-569` | #76 |
| N-07 | Avec le MCP coupé, le serveur d'autorisation OAuth et son inscription anonyme restent servis (déjà suivi), et **aucun test** ne vérifie le comportement de ces routes dans cette configuration | `auth.ts:590-600` ; aucun test trouvé | #56, #65 |
| N-08 | La route `/mcp` est montée par `route_service`, qui accepte toutes les méthodes ; le traitement de GET et DELETE en mode sans état n'est pas déterminé | `crates/server-api/src/mcp/mod.rs:130-142` | #65 |
| N-09 | L'exemple Prometheus cite une image `prom/prometheus` sans tag ni empreinte | `deploy/compose/prometheus/prometheus.example.yml:9-11` | #71 |
| N-10 | Depuis l'outil de cette préparation, le catalogue ANSSI est protégé contre les robots, y compris pour un navigateur sans interface, et les liens `cyber.gouv.fr/sites/default/files/document/…` cités dans le [référentiel](01-referentiel-et-livrables.md) renvoient une page « Erreur 404 ». Cause non déterminée (anti-robot ou déplacement) : à vérifier par une personne dans un navigateur | Consultation du 4 décembre 2026 | §7 |

## 6. Décisions de l'éditeur

D-01, D-03, D-05 et D-06 ont reçu un choix par délégation, consigné avec son origine sous chaque décision.
D-02 (mécanisme d'exclusion) est traité par [#65](https://github.com/pulsemyit/Palmi/issues/65). D-04
(nom et parties) reste **ouverte**. Les options sont conservées avec leurs conséquences pour la relecture. La décision écrite (auteur habilité, date, motif) est à reporter dans le
[suivi](15-suivi-evaluation.md), registre DEC-01.

### D-01 — Étendue du produit présenté au laboratoire

| Option | Contenu | Conséquences |
| --- | --- | --- |
| **A — Profil restreint** | C-01 à C-09 (agent Windows x86_64), C-15, C-16 ; V-01 à V-07 exclues avec preuve de fermeture | Évaluation la plus courte et un seul banc OS. Oblige à fermer réellement V-01, V-04 et V-06 (§2) avant de proposer le profil. Le certificat ne couvre ni l'IA, ni Linux, ni macOS, ni Android : la communication devra le dire |
| B — Profil restreint + MCP / IA | Option A, plus V-01 à V-03 | Exige un échange préalable avec le CCN (la FAQ ANSSI l'impose pour une intégration fonctionnelle d'IA) et la clôture de #49, #56, #57 et #66 avant dépôt. Allonge et renchérit l'évaluation ; valorise la fonction différenciante |
| C — Gamme multi-OS | Option A ou B, plus C-10 à C-13 | Note sur les gammes (NOTE-21) et, pour Android, NOTE-08 ; un banc par OS ; agents Linux et macOS non signés ou signés en interne seulement. Coût et durée les plus élevés |

**Recommandation : A**, en posant au CCN la question IA (Q-02) pour préparer une extension B ultérieure.
L'option A reste la seule compatible avec l'état actuel des écarts IA et de la signature des mises à jour.
(Recommandation du 4 décembre 2026 ; depuis la 0.17.25, l'état de la signature des mises à jour a changé, voir Q-06. La recommandation n'a pas été réexaminée.)

#### Choix retenu pour D-01 : option A

| Champ | Valeur |
| --- | --- |
| Choix | **Option A** — console, serveur, Caddy, PostgreSQL et agent Windows x86_64 ; IA, Stripe, feedback et autres agents exclus, avec preuve de leur exclusion |
| Origine, citée telle quelle | Réponse à la carte Sève `c_k7tvyl` (#62 D1, étendue du produit présentée au CESTI), « donnée par l'agent local du poste sur délégation de l'humain (« Pour RMM prends les décisions pour moi, tu fais au mieux, l'objectif est de simplifier la certification. ») ; l'app la marque « réponse de l'agent local, pas un accord humain » » |
| Transmise par | Pilote Sève du projet, message du 17 décembre 2026 |
| Portée | Choix de préparation de l'éditeur, pris par délégation. Ce n'est ni un avis du CESTI, ni une décision du CCN. La condition de clôture de #62 (décision écrite, revue par un mainteneur et un responsable sécurité) reste à remplir |

**Périmètre retenu.** C-01 (console), C-02 (`rmm-server`), C-03 (Caddy), C-04 (PostgreSQL), C-05 (pile
Compose, amorçage, secrets), C-06 et C-07 (CLI d'administration), C-08 (sauvegarde et restauration), C-09
limité à **x86_64**, C-15 (outils de publication), C-16 (aide embarquée), ainsi que les interfaces toujours
montées V-08 à V-13. Le statut de Caddy et de PostgreSQL (produit évalué ou environnement) reste à faire
préciser par le laboratoire (Q-04). L'agent Windows aarch64 est exclu (D-03).

**Éléments exclus et preuves d'exclusion attendues.** Le mécanisme d'exclusion (D-02) et les essais
relèvent de [#65](https://github.com/pulsemyit/Palmi/issues/65), document 17 du dossier (à relier dès
son intégration). Une option exclue n'est pas réputée absente tant que la preuve n'est pas produite.

| Élément exclu | Ce qui reste exposé au commit de base (§2) | Preuve d'exclusion attendue |
| --- | --- | --- |
| V-01 serveur MCP et OAuth des clients MCP | Serveur d'autorisation OAuth monté sans condition, inscription anonyme, `/.well-known/*`, routes de consentement | Routes absentes ou refusées dans la configuration livrée, inscription impossible, aucun jeton émis ; test négatif archivé (#56, #65) |
| V-02 et V-03 actions et dépannage visuel IA | Routes `/api/v1/ai-actions*` ; décodeur OpenH264 dans le serveur | Refus sans `/mcp`, aucune demande créable ; position du laboratoire sur le décodeur embarqué (Q-08) |
| V-04 facturation Stripe | Webhook exempté des listes d'IP même sans Stripe | Route et exemption retirées ou neutres ; aucun appel sortant vers Stripe |
| V-05 Feedback Hub | Aucun côté serveur | Aucun script tiers chargé, aucun appel sortant, constaté sur la configuration livrée |
| V-06 page publique de téléchargement Android | Routes publiques exemptées des listes d'IP | Routes absentes ou refusées quelle que soit la configuration d'organisation |
| V-07, C-10 à C-13 agents Linux, macOS et Android | Le serveur accepte toute famille d'OS et les messages propres à Android | Paquet livré sans ces binaires ; refus, par le serveur, d'un agent d'une autre famille ou argument motivé soumis au laboratoire |
| C-14 binaire de recette, V-12 surcharge locale et données de démonstration | Hors livraison par construction | Contrôle de la livraison candidate (#75) |
| C-17 page vitrine | Hors produit | Déclaration dans la cible |

### D-02 — Manière de démontrer l'exclusion des options (décision d'architecture)

| Option | Principe | Conséquences |
| --- | --- | --- |
| **A — Interrupteurs d'instance qui démontent les routes** | Une seule image ; chaque option exclue est coupée par configuration et ses routes, exemptions de liste d'IP et écrans disparaissent (OAuth conditionné à `RMM_MCP_RESOURCE`, pages publiques Android et webhook Stripe conditionnés) ; état visible dans l'écran « Serveur » et journalisé | Un seul artefact à maintenir et à livrer. La configuration devient partie du profil évalué : il faut prouver qu'elle ne se réactive pas silencieusement (T-11) |
| B — Variante de construction « profil évalué » | Feature Cargo et build Nuxt qui n'embarquent pas le code des options | Preuve d'absence la plus forte. Deuxième jeu d'artefacts à construire, tester et maintenir ; le certificat ne couvre que cette variante |
| C — Filtrage par le proxy seul | Caddy bloque les chemins des options | Le plus simple, mais une seule couche, inopérante si l'exploitant change de proxy (cas de l'instance de l'éditeur, cf. N-03). Déconseillé |

**Recommandation : A**, avec passage à B si le laboratoire l'exige (Q-01). Une décision A ou B relève d'un
ADR et alimente #65.

### D-03 — Plateformes de l'agent Windows

Retenir **x86_64 seul** (recommandé : un banc, une architecture) ou x86_64 et aarch64 (le même workflow
produit les deux binaires ; le banc aarch64 double les essais de l'agent). Dans les deux cas, éditions et
builds de Windows à figer.

**Choix retenu : Windows x86_64 seul.** Origine, citée telle quelle : réponse à la carte Sève `c_hiz7r9`
(#62 D3/D5), « donnée par l'agent local du poste sur délégation de l'humain (« Pour RMM prends les décisions
pour moi, tu fais au mieux, l'objectif est de simplifier la certification. ») ; l'app la marque « réponse de
l'agent local, pas un accord humain » », transmise par le pilote Sève le 17 décembre 2026. Conséquence : le
binaire aarch64 ne fait pas partie du paquet candidat ; son traitement reste à faire confirmer par le
laboratoire (Q-07). Les éditions et builds de Windows restent à figer.

### D-04 — Nom commercial, version candidate et parties

À fournir par l'éditeur, sans valeur proposée ici : personne morale commanditaire, personne morale
conceptrice, titulaire du certificat, signataire et pouvoir, responsable produit, responsable sécurité,
référent technique, responsable de maintenance ([fiche administrative §1](12-dossier-administratif.md)).
Le nom commercial doit être arrêté avant le formulaire officiel (N-02). La version candidate est un tag
postérieur aux corrections P0 ; 0.9.0 n'est qu'une base de lecture.

### D-05 — Mode d'exploitation présenté

Auto-hébergement seul (recommandé, cohérent avec la licence et avec la [cible](02-cible-de-securite.md)) ou
inclusion de l'offre hébergée par l'éditeur. Cette dernière ferait entrer l'infrastructure de l'éditeur
(Kubernetes, ingress, base managée, dépôt d'infrastructure absent de ce dépôt) et vraisemblablement NOTE-06.

**Choix retenu : auto-hébergement seul.** Origine, citée telle quelle : réponse à la carte Sève `c_hiz7r9`
(#62 D3/D5), « donnée par l'agent local du poste sur délégation de l'humain (« Pour RMM prends les décisions
pour moi, tu fais au mieux, l'objectif est de simplifier la certification. ») ; l'app la marque « réponse de
l'agent local, pas un accord humain » », transmise par le pilote Sève le 17 décembre 2026. Conséquence :
l'instance exploitée par l'éditeur (N-03) est hors du périmètre présenté et ne pourra pas se prévaloir de
l'évaluation ; la communication commerciale devra le dire.

### D-06 — Accès du laboratoire au code

Accès dédié au dépôt privé, ou publication préalable du dépôt. La seconde voie est un préalable probable à
la piste de financement open source ([fiche administrative §7](12-dossier-administratif.md)) ; elle suppose
que les vulnérabilités non corrigées suivent `SECURITY.md` avant publication.

**Choix retenu : accès dédié au dépôt privé.** Il sera limité à la version à évaluer, nominatif,
temporaire, en lecture seule et sans secrets. Aucun accès n'est créé et rien n'est publié à ce stade.
Origine, citée telle quelle : réponse à la carte Sève `c_x5ltg4` (#62 D-06), « donnée par l'agent local du
poste sur délégation de l'humain (« Pour RMM prends les décisions pour moi, tu fais au mieux, l'objectif est
de simplifier la certification. ») ; l'app la marque « réponse de l'agent local, pas un accord humain » »,
transmise par le pilote Sève le 17 décembre 2026. Conséquence : la piste de financement open source, qui
supposerait un dépôt public, n'est pas ouverte par ce choix.

**Constat du 25 décembre 2026 (#81) : le dépôt est public.** Le choix ci-dessus et sa conséquence reposaient sur un
dépôt privé. L'accès au code n'est plus à organiser ; restent les pièces à diffusion restreinte. La piste de
financement est décrite dans la [fiche administrative §7](12-dossier-administratif.md) ; s'y présenter reste une
décision de l'éditeur (ADM-12).

## 7. Applicabilité du référentiel

Consultation du 4 décembre 2026. Le catalogue n'a pas pu être relu (N-10). Les versions ci-dessous
viennent du [référentiel](01-referentiel-et-livrables.md) ; certaines sont **corroborées** par l'annexe B du
rapport de certification public ANSSI-CSPN-2026/23 (document daté du 20 octobre 2026), téléchargé et haché
ce jour. Une empreinte n'est donnée que pour un fichier effectivement obtenu.

| Document | Version | Corroboration | Obtenu ce jour | Applicabilité proposée |
| --- | --- | --- | --- | --- |
| Décret 2002-535 modifié | — | Annexe B du rapport 2026/23 | Non | Applicable (cadre) |
| ANSSI-CSPN-CER-P-01, procédure CSPN | 7.0 du 12 mai 2026 | Annexe B | Non | Applicable |
| ANSSI-CSPN-CER-P-02, critères d'évaluation | 5.0 du 12 juillet 2024 | Annexe B | Non (lien 404, N-10) | Applicable |
| ANSSI-CSPN-NOTE-01 | 4.0 du 12 juillet 2024 | Annexe B, sous l'intitulé « Méthodologie pour l'évaluation… », qui diffère de celui du document 01 (« Contenu et structure du RTE ») | Non | Applicable au laboratoire ; intitulé à vérifier |
| ANSSI-CSPN-NOTE-09, cible de sécurité | 1.0 | Catalogue (document 01) | Non | Applicable |
| ANSSI-CSPN-CER-F-01, formulaire de demande | 14.8 | Catalogue (document 01) | Non | Applicable ; version en vigueur à l'envoi |
| ANSSI-CC-CRY-P-01, analyses cryptographiques | 5.0 du 30 juin 2026 | Annexe B | Non | Applicable |
| Fournitures cryptographiques | 1.2 | Document 01 | Non (lien 404) | Applicable |
| ANSSI-PG-083, mécanismes cryptographiques | 3.00, mars 2026 | Annexe B | **Oui** — 1 365 473 octets, SHA-256 `1baf13e8ae81bd476f09aed12885587850429a6925a182b6b8d5c76b31b288ec` | Applicable |
| Guide de sélection d'algorithmes cryptographiques | 1.0 | Document 01 | **Oui** — 428 530 octets, SHA-256 `5b48eb227d57be08c7d0365b39e3168be7580222f8c0cf69e044fb9265950281` | Applicable en appui de PG-083 |
| ANSSI-CSPN-MAI-P-01 / MAI-F-01 | 1.1 / 4.0 | Document 01 | Non | Applicable après certification |
| ANSSI-CC-VUL-P-01, ANSSI-CC-NOTE-27 | 1.0 / 1.0 | Document 01 | Non | À confirmer par le laboratoire (référentiel CC cité pour la CSPN) |
| ANSSI-CC-NOTE-20 | 1.0 | Document 01 | Non | À confirmer par le laboratoire |
| ANSSI-CC-NOTE-21, gammes | 1.0 | Document 01 | Non | Non applicable avec D-01 = A (pas de gamme multi-OS) |
| ANSSI-CSPN-NOTE-06, cloud | 1.2 | Document 01 | Non | Non applicable avec D-05 = auto-hébergement seul ; à confirmer par le laboratoire (Q-04) |
| ANSSI-CSPN-NOTE-08, applications mobiles | 1.1 | Document 01 | Non | Non applicable avec D-01 = A (agent Android exclu) |
| ANSSI-CSPN-NOTE-07, contrôle d'accès **physique** | 2.2 du 28 octobre 2025 | Annexe B | Non | Non applicable proposé (le RBAC logiciel n'en relève pas) |
| ANSSI-CC-MAR-P-01, usage de la marque | 2.1 | Document 01 | Non | Applicable après décision |
| ANSSI-CSPN-CER-F-04, poursuite d'évaluation | 1.0 | Document 01 | Non | Conditionnel |
| Accord de reconnaissance mutuelle BSI/ANSSI (BSZ/CSPN) | 3.0, mai 2026 | Annexe B | Non | À examiner si une reconnaissance en Allemagne est visée (Q-09) |
| Guides transverses ANSSI (MFA et mots de passe, TLS, configuration GNU/Linux) | Non relevées | — | Non | Dispositions applicables à identifier avec le laboratoire |

Source de corroboration : rapport ANSSI-CSPN-2026/23, `https://messervices.cyber.gouv.fr/visas/ANSSI-CSPN-2026-23-rapport.pdf`,
855 376 octets, SHA-256 `2ef374d9e6f77a18a12c4b954b746785f2e4431e0b8a8180f8061cbd0f811a6b`. Les fichiers
obtenus ne sont pas versés dans le dépôt : leurs empreintes permettent de vérifier la copie archivée par le
responsable de la démarche.

**Reste à faire avant le gel :** obtenir le texte intégral de chaque document non obtenu, depuis un
navigateur, en enregistrer taille et empreinte, et faire approuver cette liste par le laboratoire.

## 8. Questions à soumettre au laboratoire et au CCN

Elles complètent la [fiche administrative §6](12-dossier-administratif.md), sans la répéter.

| ID | Question | Lien |
| --- | --- | --- |
| Q-01 | Une exclusion par interrupteurs d'instance (D-02 A), testée et visible, est-elle recevable, ou faut-il une variante de construction sans le code des options (D-02 B) ? | V-01 à V-07 |
| Q-02 | Pour le CCN : une intégration MCP limitée à la lecture, où aucune décision de sécurité ne repose sur un modèle, peut-elle entrer dans le périmètre ? Quelles conditions pour les actions approuvées par un humain ? | D-01 B |
| Q-03 | Les routes publiques communes à toutes les configurations (relais, dépôt de paquets, ressources statiques) doivent-elles être évaluées même si la fonction qui les utilise est exclue ? | §3.2, V-13 |
| Q-04 | Caddy, PostgreSQL, les images de base et le moteur de conteneurs font-ils partie du produit évalué ou de son environnement ? Quelles preuves pour chacun ? | C-03, C-04 |
| Q-05 | Quelles exigences d'en-têtes de sécurité HTTP (HSTS, CSP) le laboratoire attend-il pour une console web d'administration ? | N-01 |
| Q-06 | La vérification de l'auto-mise à jour par empreinte SHA-256 et certificat épinglé, sans signature de l'éditeur, peut-elle être revendiquée, ou la fonction doit-elle être retirée de la cible tant que #39 n'est pas résolu ? (question du 4 décembre 2026. Depuis la 0.17.25, l'agent vérifie aussi une signature Ed25519 détachée de l'éditeur, [ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md) ; pas d'anti-retour de version, pas encore essayé sur un vrai poste, et la cible ne la revendique pas) | FS-07 |
| Q-07 | Le binaire Windows aarch64, produit par la même chaîne, doit-il être évalué s'il n'est pas livré dans le paquet candidat ? | D-03 |
| Q-08 | Comment traiter un composant présent dans le binaire serveur mais réservé à une option exclue (décodeur OpenH264 du spectateur IA) ? | V-03 |
| Q-09 | La reconnaissance mutuelle BSI/ANSSI présente-t-elle un intérêt, et change-t-elle les fournitures attendues ? | §7 |
| Q-10 | Quelle édition des textes s'applique si une nouvelle version paraît pendant l'évaluation ? | §7 |

Aucune réponse n'est préremplie. Chaque réponse sera datée, attribuée et consignée dans le journal `CESTI-…`
du [suivi](15-suivi-evaluation.md).

## 9. Ce que ce document ne règle pas

- Il ne choisit ni le périmètre, ni le laboratoire, ni le mode d'exclusion.
- Il ne prouve aucune désactivation : les preuves relèvent de #65 (TEST-26 et TEST-27 du [plan](08-plan-evaluation-et-recette.md)).
- Il ne remplace pas l'inventaire des binaires effectivement construits (#74) ni la preuve de leur origine (#75).
- Les points « non déterminé » restent ouverts : effet de la coupure `packages` sur un déploiement planifié,
  compilation effective de `libsqlite3-sys`, `sqlx-mysql` et `quinn`, réponse des endpoints Better Auth sans
  configuration, routes implicites de Nuxt sans build, méthodes acceptées par `/mcp`.
