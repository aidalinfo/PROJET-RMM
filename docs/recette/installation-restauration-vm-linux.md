# Recette — installation puis restauration complètes, répétées sur une VM Linux vierge

Exigences : CDC lot 7 critère 4 (procédure exécutée de bout en bout à partir de la seule
documentation), **E7** (documentation d'exploitation testée par un relecteur externe), **B3**
(restauration complète sur serveur vierge, parc reconnecté). Documents suivis, **à la lettre** :
[`installation.md`](../exploitation/installation.md) puis [`sauvegarde.md`](../exploitation/sauvegarde.md),
dans leur version du commit `dae3b3a`.

> **Ce que cette recette n'est pas.** C'est une **répétition**, jouée par un agent qui tenait le rôle
> d'un exploitant sans connaissance du projet, sur une VM locale et sans domaine public. Ce n'est pas la
> recette par un relecteur externe sur un vrai domaine avec un certificat ACME : **E7 et le lot 7
> critère 4 restent ouverts**. B3 au format 2 est rejouée (même VM nettoyée, voir « Limites »).

## Environnement

| Élément | Valeur |
|---|---|
| Date | 2026-11-28, de 09 h 07 à 09 h 19 (heure de Paris ; la VM est en UTC) |
| Hôte | Mac Apple Silicon, QEMU 11.1.3 avec HVF |
| VM | Debian 12.15 « genericcloud » arm64 officielle (`cloud.debian.org`, `bookworm/latest`), SHA-512 vérifiée contre `SHA512SUMS` (`32d67577…e699b9b0`) ; noyau 6.1.0-56-cloud-arm64 ; 4 vCPU, 6 Go, disque 40 Go ; cloud-init NoCloud (compte `exploit`, clé SSH générée pour l'occasion) ; réseau « user » de QEMU, SSH redirigé sur 127.0.0.1:2223 |
| Docker | Docker Engine 29.10.1, Compose v5.8.1 (dépôt apt de Docker) |
| Code | `dae3b3a` (`main`) |
| Images | run `images` n° 63 (`r_qsjrftvw4psexej1`, vert, `main`, `dae3b3a`), archives arm64 |
| Agent | run `agent-linux` n° 31 (`r_ggvjltick4xg9g6q`, vert, `dae3b3a`), `rmm-agent_0.1.0-1_arm64.deb`, non signé |
| Domaine | aucun domaine public : `RMM_DOMAIN=rmm.localhost`, autorité interne de Caddy, aucun ACME |

Images chargées (SHA-256 de l'archive, puis digest du manifeste, identique à celui affiché par
`docker images --digests` après `docker load`) :

| Image | Archive (SHA-256) | Manifeste |
|---|---|---|
| `rmm-server:dae3b3a857c3` | `12f44da51cf57935302b983797a85c5846b40cade47347c52fa17cd046d756cd` | `sha256:daf3fba8cfe82d3bd4417941d489132b0c6980ec71bd53bc76174c8837582dff` |
| `rmm-console:dae3b3a857c3` | `47dad91f566736de1727808e3d81ebeee2d4e31b1ac0e1b8df76816ff80103ce` | `sha256:3bd2c22aa6b666e5b33e56047a3150f675bad81d5b1d30eeb806ef3773b2fc97` |
| `rmm-caddy:dae3b3a857c3` | `a6ca12763e8eaccc74b0dc55a41b679fca0b9cb083dcc995bd513027517177df` | `sha256:4cc16c945fd872d80547ac34980e6a8e64ff7623866065ff07ab9e46e3954361` |
| `postgres:17.12-trixie` | tirée de Docker Hub par `docker compose` | `sha256:97fb53376be3e4fb1a8a61421daa69dcc3bf2fa39bda3259f5245f9a455af1a9` |

Paquet de l'agent : SHA-256 `eb4f245b5a64619c8064557d8652e1ad2efdd50e185c7f24cfda0f6e57c60a29`,
égale à celle de `manifest.json` de l'artefact.

## Étapes jouées et résultats

Heures de Paris, durées mesurées.

### Installation (installation.md § 2 à § 8)

| Étape | Commande suivie | Résultat | Durée |
|---|---|---|---|
| VM | démarrage de l'image vierge | SSH joignable | 17 s |
| § 2 Docker | **la doc ne dit pas comment** ; `docker.io` de Debian 12 est en 20.10 (< 25 exigé) : dépôt apt de Docker (`docker-ce`, `docker-compose-plugin`), plus `git` absent de l'image | Docker 29.10.1, Compose v5.8.1 | 40 s |
| § 4 code | `git clone https://github.com/aidalinfo/PROJET-RMM.git /opt/rmm` | **échec** : dépôt privé (`could not read Username`). Repli : `git archive dae3b3a` copié par `scp` dans `/opt/rmm` (appartenant au compte `exploit`) | — |
| § 4 images | `seve ci download <run> -n rmm-*-arm64 -D images` **sur le Mac** (pas de `seve` sur un serveur), `scp` dans `deploy/compose/images/`, puis `docker load -i images/dist/rmm-*-linux-arm64.tar` | « Loaded image: rmm-…:dae3b3a857c3 », digests conformes aux `.tar.json` | 2 s |
| § 5 `.env` | `cp .env.example .env`, `./generate-secrets.sh`, `RMM_DOMAIN=rmm.localhost` et `RMM_*_IMAGE` | trois secrets générés, `.env` en 0600 | — |
| § 6 démarrage | `docker compose up -d` | les cinq services dans l'ordre décrit ; `console-migrate` sort en 0 | 14 s (prêt à 25 s) |
| § 6 vérifications | `curl -sI https://console.rmm.localhost/` | **sans l'autorité de Caddy : erreur 60** ; avec `--cacert` (racine copiée comme au § 12) : `HTTP/2 200` | — |
| | `cert-fingerprint` puis `openssl s_client … -servername agents.rmm.localhost` | même empreinte `d9cd7e0ac729e083268d55776fdf19d80c61d0cd8ee548bcac6fbda39d136db4` : passage TCP prouvé | — |
| § 7.1 | `docker compose exec caddy wget -qO- http://rmm-server:8080/readyz` | `prêt` (et `healthz` : `ok`) | — |
| § 7.2–7.3 amorçage | `mkdir -m 700 amorcage`, fichier d'amorçage (administrateur `from: generate`, organisation interne, groupe, jeton ; organisation cliente et groupe), `docker compose run --rm -T --user … console-admin bootstrap` | 6 éléments créés, code 0, jeton et mot de passe écrits en 0600 | 1 s |
| § 7.4 idempotence | même commande | 6 « existait », 0 créé | — |
| connexion | `POST /api/auth/sign-in/email` en HTTPS (mot de passe lu dans le fichier 0600, corps par l'entrée standard), `/api/auth/token`, `GET /api/v1/...` | 200 ; `install-info` rend l'URL et l'empreinte | — |
| § 8 agent | `apt-get install ./rmm-agent_0.1.0-1_arm64.deb`, puis `rmm-agent install --server-url wss://agents.rmm.localhost/agent --pin <empreinte> --enrollment-token-file /root/jeton.txt` (agent-linux.md § 2) | enrôlé en moins d'une seconde, jeton effacé de `agent.toml` ; machine `online` par `GET /api/v1/machines` | 9 s jusqu'au constat par l'API |

De l'image vierge à l'agent en ligne : **3 min 30 s**.

Données créées avant la sauvegarde : un paquet `.deb` téléversé dans le dépôt
(`PUT /api/v1/package-versions/{id}/file`, fichier `sha256/eb4f24…` dans `rmm_packages-data`) et une
exécution `sh` sur la machine (`completed`, code 0). Comptes relevés en base : 1 compte, 2
organisations, 2 membres, 1 machine `online`, 2 groupes, 1 jeton, 1 paquet, 1 version, 1 exécution,
10 lignes d'audit, 2 lignes d'audit de l'instance, 343 logiciels inventoriés.

### Sauvegarde (sauvegarde.md § 2 à § 4)

| Étape | Résultat |
|---|---|
| § 2 clés age | générées **sur le Mac** (poste de l'exploitant) ; `install -m 0644 … /etc/rmm/` **échoue** : `/etc/rmm` n'existe pas. Créé par `sudo install -d -m 0755 /etc/rmm`. `age` 1.1.1 est dans Debian 12 (la doc cite Debian 13) |
| § 2 bis signature | `ssh-keygen … -f /etc/rmm/rmm-sauvegarde-signature` : il faut `sudo` (`/etc/rmm` à root), la clé privée est alors à root en 0600 ; clé publique copiée au coffre (Mac) puis retirée du serveur |
| § 3 `sauvegarder.sh` | lancé **en root** (`sudo`, comme la ligne cron : sinon la clé de signature est illisible). **1,1 s**, code 0. Format `rmm-sauvegarde/2`, **quatre archives** (`base.dump.age`, `materiel-crypto.tar.age`, `paquets.tar.age` avec 1 fichier, `configuration.env.age`) plus `manifeste.txt` et `manifeste.txt.sig` |
| manifeste | images et digests de la pile, empreinte du certificat agents = celle servie, `paquets_source=volume`, `paquets_nombre=1` ; **pas de `version_depot`** (`/opt/rmm` n'est pas un clone git, conséquence du repli du § 4) |
| § 4 `verifier.sh` sans clé (serveur) | intégrité OK, provenance signalée comme non vérifiée |
| § 4 `verifier.sh` complet (Mac, sans Docker) | signature valide, quatre déchiffrements, dépôt de paquets « 1 fichier(s), noms conformes », empreinte du certificat conforme : **code 0 en 0,5 s** |

### Perte simulée

Sur la **même VM** : `docker compose down -v`, `rm .env`, puis suppression de `/opt/rmm` (dont
`amorcage/`), de `/srv/sauvegardes-rmm`, de `/etc/rmm` et des quatre images. Restent Docker, `age` et
l'agent, **laissé en marche** : il perd sa session et retente (« Connection refused »).

### Restauration (sauvegarde.md § 5 et § 6)

| Étape | Résultat | Durée |
|---|---|---|
| § 5.1 préparation | code (`git archive`) et `docker load` des trois archives | 2 s |
| § 5.2–5.3 | clés age privées et copie de confiance de la clé publique de signature dans `~/cle` (0700, fichiers 0600), sauvegarde copiée dans `/srv/restauration` | — |
| § 6 essai isolé (B2) | sans `--image-serveur` : **code 3** (« image rmm-server:local absente ») ; avec `--image-serveur rmm-server:dae3b3a857c3` : matériel lu par le vrai binaire, empreinte conforme, volume d'essai supprimé | 9 s |
| § 5.3 `restaurer.sh` (compte `exploit`) | les sept étapes : signature valide, `.env` restauré en 0600 et images affichées, `docker compose create`, matériel écrit et relu, **dépôt de paquets : 1 fichier conforme à son empreinte**, `pg_restore` (« 1 machine(s) inscrite(s) »), démarrage, **empreinte servie identique au manifeste** ; code 0 | **13,8 s** |
| retour du parc | l'agent se reconnecte **3 s** après la fin du script, même `agent_id`, **sans nouveau jeton** ; `enrolled_at` inchangé, machine `online` par l'API | — |
| données | mêmes comptes en base qu'avant la sauvegarde (le seul écart, 344 logiciels au lieu de 343, est `age`, installé entre le relevé et la sauvegarde puis réinventorié) | — |
| dépôt restauré | version du paquet `ready`, même SHA-256 ; **déploiement** de ce paquet sur la machine : `succeeded`, code 0 (« rmm-agent is already the newest version ») : l'agent a téléchargé le fichier depuis le dépôt restauré et vérifié son empreinte | 9 s |
| console | connexion HTTPS et jeton de l'API avec un **nouvel** administrateur créé par la CLI (voir écart 9) : le `BETTER_AUTH_SECRET` restauré signe bien les jetons | — |
| § 5.4 après | clés privées effacées (`shred -u`), nouvelle clé de signature, `sauvegarder.sh` de nouveau vert | — |

**Second passage.** Une seconde sauvegarde, faite sur l'instance restaurée et signée par la nouvelle
clé, a été vérifiée (refusée avec l'ancienne clé publique, acceptée avec la nouvelle), puis restaurée
après `down -v` et `rm .env` sur la même VM : code 0, agent reconnecté **13 s** après la coupure.

## Écarts entre la documentation et la réalité

| # | Où | Écart | Suite |
|---|---|---|---|
| 1 | installation.md § 2 | Docker Engine 25 exigé, sans méthode ; le paquet `docker.io` de Debian 12 est en 20.10 | doc corrigée : dépôt apt de Docker |
| 2 | installation.md § 4 | `git clone` d'un dépôt **privé** : échoue sans identifiants | doc corrigée : accès au dépôt requis, ou archive du commit copiée |
| 3 | installation.md § 4 | `seve ci download` présenté comme lancé sur le serveur ; `seve` n'y est pas | doc corrigée : télécharger sur un poste qui a `seve`, copier au serveur |
| 4 | installation.md § 4, § 7 | compte propriétaire de `/opt/rmm` non dit ; `git clone` dans `/opt` demande root, la suite (`.env`, `amorcage/`, `--user`) suppose le compte de l'exploitant | doc corrigée |
| 5 | installation.md § 6 | sans domaine public, `curl -sI` échoue (autorité interne de Caddy) ; le mode « fichier de production + `rmm.localhost` » sur un serveur n'est pas décrit | doc corrigée (§ 12, répétition sur une VM Linux) |
| 6 | installation.md § 1, sauvegarde.md § 1 | tables Better Auth annoncées dans `public` ; **constatées dans `rmm`** | doc corrigée ; cause probable signalée (défaut B) |
| 7 | sauvegarde.md § 2 | `install … /etc/rmm/` échoue : répertoire absent ; « Debian 13 » alors que `age` est dans Debian 12 | doc corrigée |
| 8 | sauvegarde.md § 2 bis, § 3, § 5 | compte d'exécution non dit : la clé de signature est à root, donc `sauvegarder.sh` en root ; `restaurer.sh` sous le compte qui possède `/opt/rmm` (le `.env` restauré lui appartient) | doc corrigée |
| 9 | installation.md § 7.4, sauvegarde.md § 5 | le mot de passe **généré** de l'administrateur vit dans `amorcage/`, qui n'est pas sauvegardé ; la doc fait supprimer les fichiers générés sans dire de les mettre au coffre. Je ne l'avais pas mis au coffre : après la perte, l'ancien compte (restauré en base) n'a pas pu être essayé, un second administrateur a été créé par la CLI | doc corrigée : mettre au coffre avant de supprimer |
| 10 | sauvegarde.md § 6 | `--image-serveur` présenté comme facultatif ; son défaut `rmm-server:local` n'existe pas quand les images viennent de la CI (code 3) | doc corrigée |
| 11 | sauvegarde.md § 1 | `version_depot` absent du manifeste quand `/opt/rmm` n'est pas un clone git | doc corrigée |
| 12 | installation.md § 7.2, § 13 | après la première restauration, `deploy/compose/amorcage/` existait, à `root:root` en 0755 : `mkdir -m 700 amorcage` échoue (« File exists ») et la CLI répond « écriture impossible … (EACCES) » | doc corrigée : créer `amorcage/` avant toute commande `console-admin`, reprise par `chown` ; cause : défaut A |

## Défauts signalés (scripts ou code, non corrigés ici)

- **A. `amorcage/` créé à root par Docker.** Constaté après la première restauration. Cause, d'après
  l'ordre des commandes : avant le `mkdir -m 700 amorcage`, j'avais lancé
  `docker compose run … console-admin --help`. Le service monte `./amorcage` en syntaxe courte ; quand
  le dossier source n'existe pas, le démon Docker le crée lui-même, à `root:root` en 0755. Cohérent
  avec les contre-essais : ni `restaurer.sh`, ni `docker compose create` ou `up -d` (le service, sous
  profil, n'est pas créé), ni le second passage (pas de `console-admin` avant le `mkdir`) ne le
  recréent. Explication non revérifiée par un essai isolé. Doc corrigée (créer le dossier avant toute
  commande `console-admin`) ; correctif possible dans `deploy/compose/docker-compose.yml` : bind en
  syntaxe longue avec `bind: create_host_path: false`, pour qu'un dossier absent donne une erreur au lieu
  d'un dossier à root.
  **Corrigé** (`af03015`) : c'est ce bind en syntaxe longue qui est livré. Non rejoué sur une VM.
- **B. Schéma des tables Better Auth non déterministe (hypothèse).** `db:migrate` crée ses tables sans
  schéma explicite, donc dans le premier schéma du chemin de recherche du rôle `rmm` (`"$user", public`
  par défaut) : `rmm` si rmm-server a déjà créé ce schéma, `public` sinon. Les deux services démarrent
  en même temps (§ 6). Constaté : `rmm`. Sans effet sur la sauvegarde (`pg_dump` de toute la base), mais
  la documentation ne peut pas nommer le schéma avec certitude. À confirmer par le responsable de la
  console.
  **Confirmé et corrigé** (ADR 0013, `6013081`, puis `d81da9f`) : les tables Better Auth sont désormais
  dans le schéma `auth`, fixé par la console ; `db:migrate` y déplace celles d'une instance existante
  (`public` ou `rmm`), seulement si elles sont reconnues à leurs colonnes (`d81da9f`). Déplacement
  vérifié sur un vrai volume, pile locale (images `6d4445d`, avant `d81da9f`) :
  [retour-arriere-scm.md, 2e passe](retour-arriere-scm.md#2e-passe-après-355a3eb--succès-côté-serveur-seulement-après-la-bascule). Non rejoué sur une VM Linux.
- **C. `restaurer.sh --materiel-seul --essai`** pourrait prendre par défaut l'image `rmm-server` du
  manifeste au lieu de `rmm-server:local` (écart 10).
  **Corrigé** (`af03015`) : l'image inscrite au manifeste signé passe d'abord (référence, puis
  identifiant), puis celle du `.env`, puis `rmm-server:local` ; testé en CI (`backup-scripts`), non
  rejoué sur une VM.

## Limites : ce qui n'a pas été couvert

- **Pas de recette externe** (E7, lot 7 critère 4) : l'exploitant était un agent, pas un relecteur
  externe.
- **Pas de domaine public ni d'ACME** : `rmm.localhost`, autorité interne de Caddy ; DNS et port 80
  non éprouvés. Aucun accès depuis l'extérieur de la VM (le port 443 du Mac est déjà pris) : la console
  a été jointe par `curl` dans la VM, **pas avec un navigateur**, et la double authentification n'a pas
  été activée.
- **Même VM** pour la restauration, nettoyée (pas de seconde VM : disque du Mac presque plein, une seule
  VM lourde à la fois). Docker et `age` n'ont pas été réinstallés ; l'agent tournait sur le serveur
  lui-même, donc le changement de DNS n'a pas été joué.
- Liste d'IP et reprise E8 (§ 11), SMTP, montée de version (§ 10, E6), migration du dépôt (§ 11 de
  sauvegarde.md) : non joués.
- arm64 seulement ; x86_64 non rejoué.
- La CI ne vérifie rien de ce qui précède : la recette est à rejouer à chaque jalon (B3).
