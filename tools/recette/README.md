# Clients de recette

Petits clients qui jouent les vérifications **réelles** consignées dans [`docs/recette/`](../../docs/recette/)
contre une pile locale et une machine enrôlée (VM Windows). Ils parlent à l'API de la console comme le
ferait la console elle-même ; ils ne remplacent ni la console ni les tests automatisés.

> **Ces scripts ne tournent pas en CI.** Ils exigent une pile démarrée, un agent réel en ligne et, pour
> le bureau distant, une session Windows : rien de cela n'existe dans les jobs Sève. Ils ne sont ni
> lancés ni vérifiés par `seve test` ; une modification de l'API peut les casser sans qu'aucun job ne le
> signale.

## Prérequis

- **Pile compose locale** : `deploy/compose` avec `docker-compose.local.yml` et le profil `seed`
  (comptes de développement, mot de passe commun `RMM_SEED_PASSWORD` dans le `.env`) ; voir
  `docs/exploitation/installation.md` (mode local) et `deploy/compose/docker-compose.local.yml`.
- **Une machine enrôlée** et en ligne ; son identifiant (UUID) se lit par `./api.sh GET /api/v1/machines`.
- `bash`, `curl` (≥ 7.55, pour `-H @fichier`), `python3` (corps JSON de `run.sh`, `deploy.sh`, `api.sh login`).
- **Node ≥ 22** pour `term.mjs` et `desk.mjs` : ils utilisent `fetch` et `WebSocket` natifs, sans
  dépendance npm.
- **ffmpeg** pour décoder le flux enregistré par `desk.mjs` (`flux.h264`).

## Variables

| Variable | Rôle | Défaut |
|---|---|---|
| `RMM_BASE_URL` | URL de la console | `https://console.rmm.localhost` |
| `RMM_ENV_FILE` | chemin du `.env` de la pile locale ; `api.sh login` y lit `RMM_SEED_PASSWORD` | obligatoire pour `login` sans `RMM_PASSWORD_FILE` |
| `RMM_PASSWORD_FILE` | fichier `0600` qui contient le seul mot de passe du compte (instance amorcée par `console-admin`, sans comptes de seed) ; prioritaire sur `RMM_ENV_FILE` | — |
| `RMM_STATE_DIR` | cookies de session (`jar.txt`) et corps temporaires, dossier en 0700 | `$TMPDIR/rmm-recette` |
| `RMM_CA_FILE` | autorité qui a signé le certificat de la console (pour `curl --cacert`) | — |
| `RMM_INSECURE` | `1` : `curl -k` (pile locale seulement, voir plus bas) | `0` |
| `RMM_JWT` | jeton de l'API pour `term.mjs` et `desk.mjs` (`$(./api.sh token)`) | obligatoire |
| `RMM_DESK_KEY` | touche injectée par `desk.mjs` (code `KeyboardEvent.code`) | `Space` |

Aucun secret ne passe en argument de ligne de commande (CDC S11) : le mot de passe est lu dans le
fichier `RMM_PASSWORD_FILE` (refusé s'il est lisible par d'autres) ou dans le `.env`, et envoyé à `curl` par l'entrée standard, le jeton passe par un descripteur (`-H @<(…)`) ou par
`RMM_JWT`. Les scripts n'écrivent rien dans le dépôt.

## Certificat de la pile locale

En mode local, Caddy sert la console avec un certificat de **son autorité interne**, que le poste ne
connaît pas. Deux façons de faire :

- **Préférée** : récupérer la racine de l'autorité interne de Caddy (volume `caddy-data`, monté sur
  `/data` ; Caddy la range sous `/data/caddy/pki/authorities/local/root.crt`), puis
  `RMM_CA_FILE=root.crt` pour les scripts shell et `NODE_EXTRA_CA_CERTS=root.crt` pour Node.
- **Repli** : `RMM_INSECURE=1` (shell) et `NODE_TLS_REJECT_UNAUTHORIZED=0` (Node).

> **Avertissement.** `NODE_TLS_REJECT_UNAUTHORIZED=0` (et `RMM_INSECURE=1`) désactivent toute
> vérification de certificat. Ce n'est admis **que contre la pile locale** au certificat interne de
> Caddy, sur le poste du développeur. Jamais contre une instance réelle : le jeton de l'API et le mot de
> passe partiraient vers quiconque intercepte la connexion. C'est pour cela que la variable n'est plus
> posée dans les scripts : l'appelant la pose lui-même, en connaissance de cause.

## Scripts

### `api.sh` — session et appels de l'API

```bash
export RMM_ENV_FILE=/chemin/vers/deploy/compose/.env RMM_INSECURE=1
./api.sh login                         # admin@rmm.test par défaut ; « ./api.sh login tech@… » pour un autre compte
./api.sh GET /api/v1/machines
./api.sh POST /api/v1/packages '{"name":"7-Zip"}'
./api.sh POST /api/v1/executions @corps.json
export RMM_JWT=$(./api.sh token)       # pour term.mjs et desk.mjs
```

`login` ouvre une session Better Auth (`/api/auth/sign-in/email`) et garde le cookie dans
`RMM_STATE_DIR` ; chaque appel obtient un JWT frais par `/api/auth/token` (ADR 0002).

### `run.sh` — exécuter un script PowerShell

```bash
./run.sh <machine> system script.ps1          # ou logged_on_user
```

Interpréteur : `RMM_RUN_SHELL` (`powershell` par défaut ; `cmd`, `sh`, `bash`), ex.
`RMM_RUN_SHELL=bash ./run.sh <machine> system script.sh` pour un agent Linux ou macOS.

Crée l'exécution (`POST /api/v1/executions`, délai 900 s), interroge les résultats toutes les 3 s jusqu'à
un statut final, puis affiche statut, code de retour, durée et la fin de stdout et stderr.

### `deploy.sh` — déployer une version de paquet

```bash
./deploy.sh <package_version_id> <machine> "nom du déploiement"
```

Crée le déploiement (`POST /api/v1/deployments`), suit la cible toutes les 5 s jusqu'à
`succeeded*`, `failed`, `offline` ou `cancelled`, puis affiche la durée, le statut, le code, la raison
d'échec et la fin du journal de la cible. Le dépôt du paquet et de sa version se fait au préalable par
`api.sh` ou par la console.

### `term.mjs` — terminal interactif

```bash
NODE_EXTRA_CA_CERTS=root.crt node term.mjs <machine> powershell system 'whoami' 'Read-Host "nom"' 'Jean'
```

Ouvre une session de terminal (`POST /api/v1/machines/{id}/terminal-sessions`, 100×30), rejoint la jambe
spectateur du relais, envoie chaque argument comme une ligne (2,5 s d'écart), termine par `exit 7` et
affiche la sortie (séquences ANSI retirées), les trames de contrôle (`exited`, fin côté agent) et le code
de fermeture du WebSocket. Deux commandes spéciales : `@resize:132x43` envoie un redimensionnement
(trame de contrôle `resize`), `@close` ferme le WebSocket **sans** `exit` (le technicien ferme l'onglet ;
le relais garde la session 60 s, puis l'agent tue le terminal).

### `desk.mjs` — bureau distant

```bash
NODE_EXTRA_CA_CERTS=root.crt node desk.mjs <machine> ./sortie 20
ffmpeg -i ./sortie/flux.h264 -frames:v 1 ./sortie/image.png      # première image décodée
```

Ouvre une session de bureau (`POST /api/v1/machines/{id}/desktop-sessions`), rejoint la jambe spectateur
et :

- affiche les messages de contrôle (`desktop_changed`, `screens`, `encoder`, `stats` par échantillon) ;
- reçoit les images : codec, image clé, dimensions, `input_seq` appliqué par l'agent et latence
  entrée → image calculée à partir de l'instant d'envoi ;
- au bout de 6 s, injecte : `ping`, cinq `pointer_move`, appui et relâche de `RMM_DESK_KEY`, `ping`,
  puis envoie le presse-papiers `recette-lot4` ;
- enregistre le flux **H.264** dans `flux.h264` (décodable par ffmpeg) ou, en repli JPEG, les **tuiles**
  de la première image clé (`tuile-<i>-<x>-<y>.jpg`) ;
- ferme proprement (1000) au bout de la durée donnée.

Lancé deux fois en parallèle, il joue le second spectateur (session rejointe, `joined: true`).

### `desk-mesure.mjs` — mesures du bureau distant (lot 4, critères 1 et 4)

```bash
NODE_EXTRA_CA_CERTS=root.crt node desk-mesure.mjs <machine> 120
RMM_DESK_MOVE_HZ=0 node desk-mesure.mjs <machine> 60       # spectateur passif (second technicien)
RMM_DESK_SCREEN=all node desk-mesure.mjs <machine> 30      # tous les écrans assemblés (ou un index)
```

Ouvre ou rejoint la session, puis pendant la durée : un `ping` par seconde (« Aller-retour » de la
console), des `pointer_move` en cercle à `RMM_DESK_MOVE_HZ` (20 par défaut) avec, pour chacun, le temps
jusqu'à la première image qui le contient (méthode A de `lot4-bureau-distant.md`, sans le décodage ni
l'affichage du navigateur), les `stats` de l'agent (img/s, kbit/s, CPU de capture). Une ligne toutes
les 10 s, puis médiane, p95 et maximum. **À lancer avec un contenu qui change à l'écran** (vidéo,
animation) : sur un écran fixe, l'agent n'envoie pas d'image (le curseur n'est pas incrusté).

### `desk-actions.mjs` — bureau distant piloté par une liste d'actions (lot 4, critères 3 et 7)

```bash
NODE_EXTRA_CA_CERTS=root.crt node desk-actions.mjs <machine> ./sortie wait:2 snap:avant sas wait:3 snap:apres
NODE_EXTRA_CA_CERTS=root.crt node desk-actions.mjs <machine> ./sortie click:858,698 "clip:texte accentué é" wait:10
```

Actions : `wait:<s>`, `key:<code>`, `keys:<c1>+<c2>` (combinaison), `sas` (Ctrl+Alt+Suppr par le
service), `click:<x>,<y>`, `move:<x>,<y>`, `wheel:<dy>` (molette, 120 par cran, négatif vers le bas),
`clip:<texte>` (presse-papiers vers le poste), `screen:<n|all>`, `keyframe`, `snap:<nom>` (image courante
en `<sortie>/<nom>.png`, décodée par ffmpeg depuis la dernière image clé ; en tuiles JPEG, agent Linux, la
dernière tuile reçue à chaque position dans `<sortie>/<nom>/<x>-<y>.jpg`). Journalise `desktop_changed`, le presse-papiers reçu du poste
(« presse-papiers reçu ») et la fin de session (refus ou silence du consentement).

### `files.mjs` — transfert de fichiers (lot 6)

```bash
NODE_EXTRA_CA_CERTS=root.crt node files.mjs <machine> ls 'C:\Temp'
NODE_EXTRA_CA_CERTS=root.crt node files.mjs <machine> put ./gros.bin 'C:\Temp\gros.bin' --cut 100000000
NODE_EXTRA_CA_CERTS=root.crt node files.mjs <machine> get 'C:\Temp\gros.bin' ./retour.bin --cut 50000000
NODE_EXTRA_CA_CERTS=root.crt node files.mjs <machine> put ./petit.txt 'C:\Temp\faux.txt' --bad-sha
```

- `ls` : liste un répertoire du poste (`GET /api/v1/machines/{id}/files`), sans chemin les lecteurs.
- `put` : calcule le SHA-256 du fichier local, ouvre le transfert (`POST …/file-transfers`), rejoint la
  jambe spectateur, envoie à partir du décalage annoncé par l'agent (`ready`) et attend `done` (empreinte
  rendue par l'agent comparée à la locale). `--cut N` coupe le WebSocket après N octets puis **reprend
  sous le même `transfer_id`** ; `--overwrite` remplace un fichier existant ; `--bad-sha` annonce une
  empreinte fausse (attendu : `failed` code `integrity`, ni fichier ni `.rmm-*.part` sur le poste).
- `get` : récupère le fichier dans un fichier local, reprend après `--cut N` au décalage reçu, puis
  compare l'empreinte du fichier assemblé à celle que donne l'agent (`EMPREINTE OK`).
- `RMM_FILES_WAIT_SECS=N` : pour une reprise après une **vraie** coupure réseau du poste, attend jusqu'à
  N s que la machine soit de nouveau joignable (ouverture refusée en 409 ou 503) au lieu d'abandonner.

Chaque tentative affiche sa durée ; l'audit (`file.upload`, `file.download`, avec chemin, taille,
empreinte, statut, durée) se lit par `./api.sh GET '/api/v1/audit?action=file.'`.
