# Installation en une commande (`deploy/install.sh`, issue #209) : procédure de recette

> **Statut : procédure écrite, PAS ENCORE JOUÉE.** La CI vérifie le script avec un faux docker, le vrai
> git et le vrai `docker compose config` (job `install-script`, `deploy/tests/run.sh`). Ce qu'elle ne peut
> pas faire, c'est une installation réelle : démarrage, ACME, amorçage, passage TCP des agents par le DNS
> public. Cette procédure couvre ce manque. Une fois jouée, consigner ici la date, la version, l'hôte et
> les écarts, puis compléter le tableau de [`README.md`](README.md).

## Banc

- Hôte **Debian 12 ou 13, ou Ubuntu 24.04, amd64**, vierge, avec une adresse publique et les ports 80 et
  443 ouverts. Docker Engine 27 ou plus récent (paquets de docker.com), `git`, `openssl`, `curl`.
- **Deux noms DNS** vers cet hôte (A, et AAAA s'il a une adresse IPv6) : `console.<domaine>` et
  `agents.<domaine>`, ou deux noms libres pour le scénario 3.
- Un poste avec un agent (Windows, Linux ou macOS) pour le scénario 2.

## Scénarios

1. **Installation, noms par défaut.** `curl -fsSLO …/deploy/install.sh`, puis
   `sudo sh install.sh --domain <domaine> --admin-email <adresse>` ; saisir le mot de passe deux fois.
   Attendu : aucune question de plus, aucun secret à l'écran, fin avec l'URL de la console, l'URL du plan
   agent et l'empreinte. Contrôles : `stat -c %a /opt/rmm/deploy/compose/.env` donne `600`,
   `stat -c %a /opt/rmm/deploy/compose/amorcage` donne `700`, `ps` ne montre aucun mot de passe pendant
   l'amorçage. Connexion à la console avec le premier administrateur, sans avoir édité de fichier.
2. **Santé et agent.** `sudo sh install.sh check` : tout `ok`, code 0. L'empreinte affichée est celle de
   `docker compose exec rmm-server /usr/local/bin/rmm-server cert-fingerprint`. Installer un agent avec
   `--server-url` (URL du plan agent affichée), `--pin` (empreinte) et le jeton
   `amorcage/jeton-interne-postes` : la machine apparaît dans le groupe « Postes ».
3. **Noms libres.** Sur un second hôte, ou après réinstallation sur un hôte vierge :
   `--console-host rmm.<domaine> --agents-host rmm-agents.<domaine>`. Attendu : la console répond sur
   `https://rmm.<domaine>`, la connexion marche (émetteur des jetons cohérent), `check` est vert et un
   agent s'enrôle sur `wss://rmm-agents.<domaine>/agent`.
4. **DNS agents manquant.** Supprimer l'enregistrement du nom des agents, attendre l'expiration du cache,
   puis lancer `check`. Attendu : code 1, lignes `ÉCHEC DNS <agents> : ne se résout pas` et `ÉCHEC agents
   <agents>:443`, alors que `passage TCP des agents en local` reste `ok`.
5. **Relance.** Relancer la commande du scénario 1 : « amorçage déjà fait », `.env` inchangé
   (`sha256sum` avant et après), aucun conteneur recréé sans raison.
6. **Instance existante.** Sur une instance installée à la main avant ce changement : `git pull`, puis
   `docker compose up -d`. Attendu : aucun conteneur dont la configuration change à cause des noms
   (`docker compose config` montre les mêmes `BETTER_AUTH_URL`, `RMM_JWT_ISSUER`, `RMM_AGENT_PUBLIC_URL`,
   `RMM_CONSOLE_HOST` et `RMM_AGENTS_HOST` qu'avant), agents toujours connectés.
7. **Mise à jour.** Quand une version plus récente existe : sans `RMM_BACKUP_DIR`, `update` refuse. Avec
   une sauvegarde de moins de 24 h (`deploy/backup/sauvegarder.sh`), `update --version <nouvelle>` bascule
   le dépôt au tag, met à jour les images, garde l'empreinte, finit par un `check` vert ; les agents se
   reconnectent seuls.
8. **Hôte arm64** (facultatif). Le script s'arrête avant toute action, en citant `--construire`.
