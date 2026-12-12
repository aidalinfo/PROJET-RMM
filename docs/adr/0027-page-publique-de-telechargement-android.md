# ADR 0027 — Page publique de téléchargement de l'agent Android, une par organisation

- **Statut :** acceptée ; les deux « Points à trancher » l'ont été le 2 décembre 2026 : publication de
  l'APK en production (point 1) et exemption de la page de la liste d'IP de l'instance (point 2)
- **Date :** 2 décembre 2026
- **Tâche Sève :** `t_mx5rnp1w2x9o` (ouverte par la tâche `t_mx3esc796wtd`, ADR 0020)
- **Points du CDC :** §7.5 et C3 (cloisonnement), S8 (audit), S10 (droits), S11 (aucun secret en ligne
  de commande), S14 (listes d'IP) ; ADR 0015 (installeurs depuis la console), ADR 0020 (smartphones)

## Contexte

Le lot 13 (ADR 0020) installe l'agent Android par fichier : un lien **à durée limitée** (24 heures
par défaut, 7 jours au plus), créé par qui enrôle, affiché en QR code à côté du QR code d'enrôlement.
C'est adapté à un technicien qui a le téléphone en main ; ça ne l'est pas pour une organisation qui
veut **diffuser** l'application à ses utilisateurs (courriel, intranet, affiche) avant l'enrôlement.

Décision de l'humain (2 décembre 2026) : une **page publique de téléchargement, une par
organisation**, protégée ou non par un mot de passe, réglée par les rôles d'administration.

Contraintes : la page ne doit donner **que** le fichier APK (jamais un jeton d'enrôlement), ne doit
pas permettre d'énumérer les organisations, et son mot de passe doit être traité comme celui d'un
compte (haché, jamais journalisé, essais bornés).

## Options

### Où vit la page et qui vérifie le mot de passe

1. **Route Nitro de la console** qui vérifie le mot de passe avec le hachage de Better Auth et écrit
   directement le lien dans `rmm.agent_download_links`. Écarté : la couche d'accès aux données serait
   coupée en deux (une partie en TypeScript sur des tables Rust), hors du test C3 qui éprouve la couche
   Rust, et Nitro n'a pas accès au dépôt des binaires.
2. **Tout côté Rust, la console n'est qu'un écran (retenu).** Table, routes publiques et
   d'administration, hachage, limitation des essais et audit dans `server-core` / `server-api`. La
   nouvelle ressource entre dans les deux tests C3 comme les autres.

### Comment servir le fichier

1. Une nouvelle route qui sert l'APK après vérification. Écarté : second chemin de lecture du dépôt
   des binaires, et un téléchargement en réponse à un `POST` est mal géré par les navigateurs Android
   (le gestionnaire de téléchargement rejoue la requête en `GET`).
2. **Réutiliser le lien sans compte de l'ADR 0020 (retenu).** Chaque téléchargement depuis la page crée
   un lien `rmm_apk_…` de **10 minutes** sur l'APK courant ; le navigateur suit
   `/api/v1/agent-downloads/<jeton>`, déjà servi en flux, audité et hors liste d'IP de l'organisation.
   Un seul stockage, un seul chemin de lecture.

## Décision

### Ressource et droits

- Table `rmm.agent_download_pages` (migration 0021) : **une ligne par organisation**
  (`organization_id` clé primaire), `slug`, `enabled`, `password_hash`, compteur d'essais. Test C3 :
  `c3_etancheite.rs` (couche d'accès) et `c3_http.rs` (chaque route du contrat).
- Capacité **`ManageDownloadPage`** : owner et admin (`[O, O, N, N]`). Le **réglage lui-même** n'est
  lu qu'avec elle, puisque le lien donne accès au fichier.
- Routes de la console, organisation active : `GET /download-page`, `PUT /download-page`
  (`enabled`, `password` ou `remove_password`), `POST /download-page/regenerate`. Audit
  `download_page.update` (anciennes et nouvelles valeurs de `enabled` et `password_set`, et `set`,
  `removed` ou `unchanged` pour le mot de passe) et `download_page.regenerate`.
- Routes publiques, **sans compte** : `GET /download-pages/{identifiant}` (APK proposé, ou seulement
  « mot de passe demandé ») et `POST /download-pages/{identifiant}/link` (mot de passe en corps,
  rend l'APK et le lien de 10 minutes). Page de la console : `/d/<identifiant>`.

### Identifiant du lien

- **192 bits** aléatoires (`getrandom`), en base64url sans remplissage : **32 caractères**. Une forme
  impossible est refusée sans requête.
- Gardé **en clair** : l'administrateur doit pouvoir réafficher et copier le lien (contrairement au
  jeton `rmm_apk_…`, montré une fois, dont seule l'empreinte est gardée). Lire la base donne donc
  accès à la page ; ce qu'elle sert est un fichier public du produit, et le mot de passe, lui, n'est
  gardé que haché.
- **Régénérer** remplace l'identifiant : l'ancien lien donne `404` aussitôt, les essais repartent de
  zéro.

### Mot de passe

- **Même schéma que Better Auth** (`better-auth/crypto` 1.7, comptes de la console) : normalisation
  NFKC ; sel de 16 octets écrit en hexadécimal, **la chaîne hexadécimale** servant de sel à scrypt ;
  scrypt N = 16 384, r = 16, p = 1, clé de 64 octets ; forme stockée `<sel hex>:<clé hex>` ;
  comparaison en temps constant. Réalisé en Rust (crates `scrypt`, `unicode-normalization`,
  `subtle`) : `crates/server-core/src/password.rs`. **Test de compatibilité** : un haché produit par
  `hashPassword` de Better Auth 1.7.28 (job Sève `j_mx5rw0wm70ll`) est vérifié par le code Rust, y
  compris avec un « é » décomposé.
- 8 à 128 caractères (bornes de Better Auth), sans caractère de contrôle. Jamais rendu par l'API,
  jamais écrit au journal d'audit ni dans les journaux du serveur (le type `Password` n'a ni `Debug`
  lisible ni `Display`), envoyé seulement en **corps** de requête (jamais dans l'URL, donc jamais dans
  le journal d'accès du proxy).
- Chaque calcul coûte 32 Mio et quelques dizaines de millisecondes : il est fait hors du fil
  asynchrone (`spawn_blocking`), **4 à la fois** au plus sur le serveur.

### Limitation des essais

- **10 essais par fenêtre de 15 minutes et par page**, comptés en base (`attempts`,
  `attempts_window_start`), **réservés avant** le calcul scrypt par une seule requête `UPDATE … WHERE
  attempts < 10` : des requêtes simultanées ne dépassent pas la borne. Au-delà : `429
  too_many_attempts` avec `Retry-After`. Un essai réussi, un changement de mot de passe ou une
  régénération remettent le compte à zéro.
- Chaque mot de passe faux est audité dans l'organisation de la page (`download_page.unlock_failed`,
  adresse du visiteur, nombre d'essais, verrouillage), sans le mot de passe.
- Contrepartie assumée : qui connaît le lien peut **verrouiller** la page un quart d'heure en enchaînant
  les mauvais mots de passe. Remède : régénérer le lien. Une limite par adresse IP a été écartée (les
  téléphones d'une même organisation sortent souvent par la même adresse d'opérateur ou de NAT).

### Aucune énumération, rien d'autre que l'APK

- Identifiant inconnu, de forme impossible, ou page désactivée : **même `404 not_found`**, même corps.
  Aucune réponse publique ne nomme l'organisation.
- La page **protégée** ne dit rien de l'APK (version, taille, empreinte) avant le mot de passe.
- La page ne sert que l'APK courant : la plus haute version **Android** publiée et active du catalogue
  de l'instance (même règle d'ordre que la console). Aucun APK : `no_apk`, sans consommer d'essai.
- Tests : `crates/server-api/tests/pages_telechargement.rs` (parcours complet, NFKC, essais, `429`,
  régénération, `404` identiques, audit sans mot de passe ni haché), `roles.rs`, `c3_http.rs`,
  `c3_etancheite.rs`.

### Console

- Paramètres › Politiques : carte « Page de téléchargement de l'application Android », **absente** pour
  les rôles sans la capacité (`DownloadPageCard.vue`) : interrupteur, lien copiable et QR code,
  régénération confirmée, mot de passe défini, remplacé ou retiré (jamais relu).
- Page `/d/<identifiant>` (`pages/d/[slug].vue`), publique, FR/EN : version, taille, SHA-256 ; étapes
  d'une installation hors store (« Autoriser depuis cette source », Play Protect, « Autoriser les
  paramètres restreints », puis QR code d'enrôlement du technicien). Appels **sans cookie ni jeton**
  (`credentials: 'omit'`), `noindex`, `referrer: no-referrer` (l'identifiant ne part pas en
  `Referer`).

### Publication de l'APK de production

`tools/release/publish-agents.mjs --android <dossier>` publie l'APK universel en release `binary` du
système `android`, pour `aarch64` et `x86_64` (même fichier, comme le binaire universel macOS). Il
**refuse tout l'artefact** avant le moindre envoi si le manifeste n'est pas celui de l'agent Android,
si `publishable` n'est pas exactement `true`, ou si l'APK n'est pas signé `release` : un APK de
débogage ne pourrait jamais être mis à jour par un APK de production (ADR 0020).

## Points à trancher par le commanditaire

1. **Publier l'APK et ouvrir la page en production.** `docs/exploitation/agent-android.md` disait :
   « Aucun APK n'est publié par le serveur tant que le test réel de l'ADR 0020 n'a pas été joué sur un
   Pixel et un Samsung. » Le Samsung est fait (Galaxy Tab A8, 01/12/2026), **le Pixel non**. La
   fonctionnalité est construite et testée ; la publication de l'APK de production (`--android`) et
   l'activation des pages sur une instance de production attendaient l'accord explicite du
   commanditaire : soit après le test sur Pixel, soit en levant cette condition.
   **Tranché le 2 décembre 2026 : condition levée.** L'APK de production est publiable sans attendre
   l'essai sur Pixel ; il est construit et signé au tag `v*` avec les autres agents
   (`agent-android.yml`) et publié par l'administrateur avec `publish-agents.mjs --android`
   (`docs/exploitation/release.md` § 2, étape 7). Les pages peuvent être activées en production par
   chaque organisation, sous réserve du point 2.
2. **Liste d'IP de l'instance.** Le proxy (`deploy/compose/caddy/Caddyfile`, `@denied`) et le filtre
   de la console (`00.ip-filter.ts`) appliquent la liste d'IP de l'**instance** à tout l'hôte console,
   donc à `/d/…`, à `/api/v1/download-pages/…` et à `/api/v1/agent-downloads/…` (le lien de l'ADR 0020
   est dans le même cas). Sur une instance dont la liste est restreinte, un téléphone sur réseau mobile
   **n'atteint pas la page**. Rien n'est exempté par cette tâche : exempter ces chemins (et les fichiers
   de l'application `/_nuxt/…` dont la page a besoin) est une décision de posture, de même nature que
   l'exemption du serveur MCP (ADR 0018), à prendre par le commanditaire. Sans liste d'instance (cas par
   défaut), la page fonctionne.
   **Tranché le 2 décembre 2026 : « Exempter la page ».** Constat en production (0.5.0) : la page
   marchait depuis une adresse autorisée (VPN), un téléphone hors VPN recevait « Forbidden ». Sont
   désormais hors liste d'IP de l'instance **et** de celle de l'organisation, à leurs formes exactes
   seulement (tâche Sève `t_mx621vnrb8cr`) :
   - la page `/d/<identifiant>` (identifiant de 32 caractères base64url) ;
   - `GET /api/v1/download-pages/<identifiant>` et `POST /api/v1/download-pages/<identifiant>/link` ;
   - le lien `/api/v1/agent-downloads/rmm_apk_<43 caractères>` (y compris celui que crée un technicien
     depuis la console, ADR 0020 : il s'ouvre lui aussi depuis un réseau mobile) ;
   - les fichiers que charge la page, relevés sur le build de production et non supposés : `/_nuxt/…`
     (dont `builds/latest.json` et `builds/meta/…`), `/fonts/…`, `/favicon.svg` et les icônes servies
     par Nitro (`/api/_nuxt_icon/…`) ; depuis la marque PALMI (#166, lot 2), le logo `/brand/…`, `/favicon.ico`
     et `/apple-touch-icon.png`. La console est une SPA : pas de `_payload.json`, messages i18n
     dans le bundle. La garde de navigation n'appelle plus `/api/auth/get-session` sur `/d/…`.

   Restent filtrés : `/api/v1/download-page` et `/api/v1/download-page/regenerate` (réservés aux
   membres), `/api/auth/get-session`, `/login` et tout le reste. Le chemin est normalisé avant le test
   (décodage, `//`, `..`) : la console n'exempte qu'un chemin déjà normal, Caddy teste le chemin nettoyé.
   Même liste aux deux endroits : `apps/console/server/lib/download-page-exemptions.ts` (filtre de la
   console) et `@denied` du Caddyfile, vérifiés par `tests/unit/ip-filter.spec.ts`,
   `tests/unit/download-page-exemptions.spec.ts` et `deploy/compose/caddy/test-proxy.sh`. Une entrée
   d'un autre type (Traefik du cluster de production) doit recevoir la même exemption
   (`installation.md` § 11). Ce qui reste exposé : l'APK courant (public de toute façon), derrière un
   identifiant de 192 bits, un mot de passe facultatif aux essais limités et un lien de 10 minutes ;
   le code de l'interface (`/_nuxt`), qui ne contient aucune donnée.

## Conséquences

- Trois dépendances Rust de RustCrypto et Unicode (`scrypt` 0.11, `subtle` 2,
  `unicode-normalization` 0.1) ; `scrypt` et `salsa20` sont compilés optimisés même en profil de
  développement (tests).
- L'identifiant étant dans l'URL, il peut apparaître dans le journal d'accès du proxy inverse ou
  l'historique du navigateur : c'est le prix d'un lien diffusable, borné par la régénération, par le
  mot de passe facultatif et par ce que la page sert.
- Un téléchargement crée une ligne `agent_download_links` (10 minutes) et deux entrées d'audit
  (`agent_release.link`, acteur `system:download_page`, puis `agent_release.download`). Sur une page
  **sans mot de passe**, ces créations ne sont pas bornées : qui a le lien peut faire grossir la table
  des liens et le journal de l'organisation. Accepté pour cette version (le lien n'est donné qu'aux
  utilisateurs de l'organisation, et se régénère) ; une purge des liens expirés ou une borne par page
  sera à ajouter si cela se présente.
