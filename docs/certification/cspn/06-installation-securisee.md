# Guide d'installation du profil candidat

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-INST-001 |
| Révision / date | 0.4 — 25 décembre 2026 (0.3 : 24 décembre, 0.2 : 23 décembre) |
| État | Projet de guide. Étapes serveur jouées par l'éditeur sur un hôte vierge et jetable ([recette](../../recette/installation-profil-cspn.md)) ; installation depuis le paquet remis, sauvegarde et reprise répétées par l'éditeur sur la 0.17.24 ([compte rendu](../../recette/installation-reprise-banc-local.md)) ; relecture par une personne extérieure **non réalisée** ([protocole](21-essai-installation-et-reprise.md)) ; non approuvé |
| Base de code | version 0.17.20, commit `ff711e80a800e60baa1b3e98e8475f042e26a7f0` (la révision 0.1 portait sur 0.9.0) |
| Pilote proposé | Exploitation, avec validation sécurité |

Ce guide mène d'un hôte vierge à une instance dont la conformité se contrôle (§ 7). Il se suffit pour le
serveur ; le [guide d'installation général](../../exploitation/installation.md) reste la référence pour les
explications et le diagnostic. La configuration type est
[`deploy/compose/.env.cspn.example`](../../../deploy/compose/.env.cspn.example).

Le produit n'a **pas** de « mode certifié » : ce profil n'est qu'un ensemble de valeurs que l'exploitant pose
et contrôle. Ce qui n'est pas arrêté est marqué **à compléter** (§ 10).

## 1. Profil et versions

Dans le produit évalué : console, `rmm-server`, Caddy, PostgreSQL, agent Windows x86_64, en auto-hébergement
seul. Hors profil : IA et MCP, Stripe, Feedback Hub, agents Linux, macOS, Android et Windows ARM64. Ces choix
sont des décisions de l'éditeur ([périmètre § 6](16-perimetre-et-applicabilite.md)), pas un avis du
laboratoire.

| Élément | Valeur jouée le 23 décembre 2026 | Valeur du profil |
| --- | --- | --- |
| Hôte | Debian 13.8 amd64, noyau 6.12.122 | à approuver |
| Docker Engine / Compose | 29.10.2 / 5.8.1, dépôt apt de Docker | à approuver (27 au moins) |
| `rmm-server` | v0.17.20, `sha256:fca708f91bf17780ec7998dce3c2fba2b7e40881b17e90b0ed6989728a628dee` | à compléter au gel |
| `rmm-console` | v0.17.20, `sha256:14feacb00c4a86e70c14bfada693a7ab983103838d9e219cb473eb6004ccbeab` | à compléter au gel |
| `rmm-caddy` (Caddy 2.11.9) | v0.17.20, `sha256:964e7328aba50eb6a2976c69336160c702606a7afe4d8538966b8d8fce4ad784` | à compléter au gel |
| PostgreSQL | 17.12, empreinte écrite dans `docker-compose.yml` : `sha256:97fb53376be3e4fb1a8a61421daa69dcc3bf2fa39bda3259f5245f9a455af1a9` | celle du paquet remis |
| Navigateur d'administration | non joué | à compléter (nom et version exacte) |
| Poste Windows x86_64 et agent | non joués | à compléter (édition, build, version et empreinte de l'agent) |

## 2. Préparer l'hôte

Hôte Linux **amd64** dédié (les images publiques n'existent pas en arm64), 2 vCPU et 4 Go au moins, compte
d'exploitation nominatif. Appartenir au groupe `docker` équivaut à être root sur l'hôte : réserver ce groupe
à ce compte.

1. Installer Docker Engine et le greffon Compose depuis le dépôt apt de Docker
   (<https://docs.docker.com/engine/install/debian/>), puis `git`, `openssl` et `curl`. Relever les versions :

   ```bash
   cat /etc/debian_version; uname -r; docker version --format '{{.Server.Version}}'; docker compose version --short
   ```

2. Fermer ce que l'hôte ouvre de lui-même. L'image Debian utilisée écoutait sur le port 5355 (LLMNR) :

   ```bash
   sudo mkdir -p /etc/systemd/resolved.conf.d
   printf '[Resolve]\nLLMNR=no\nMulticastDNS=no\n' | sudo tee /etc/systemd/resolved.conf.d/rmm.conf
   sudo systemctl restart systemd-resolved
   ```

3. Restreindre SSH aux réseaux d'administration, au pare-feu placé **devant** l'hôte. Docker publie ses ports
   par ses propres règles : un filtre local de type `ufw` ne filtre pas 80 et 443.
4. Vérifier l'horloge : `timedatectl show -p NTP -p NTPSynchronized` doit répondre `yes` deux fois.
5. Créer deux noms DNS différents, `console.<domaine>` et `agents.<domaine>`, en A et, si l'hôte a une adresse
   IPv6, en AAAA. Ne placer **aucun** proxy ni équilibreur devant Caddy : il masquerait l'adresse des clients.

## 3. État des correctifs dont dépend ce guide

État relu sur la version ci-dessus. « Constaté » renvoie à la recette du 23 décembre 2026.

| Issue | Effet exact dans la version installée | Ce qui manque |
| --- | --- | --- |
| [#9](https://github.com/pulsemyit/Palmi/issues/9), fermée | Réseau interne en double pile, adresses fixes ; Caddy voit l'adresse réelle d'un client IPv4 ou IPv6 (constaté) | Essai depuis un vrai réseau IPv6 public ; les réseaux de la recette étaient simulés sur l'hôte |
| [#22](https://github.com/pulsemyit/Palmi/issues/22), **ouverte** | Trois rôles de connexion non superutilisateurs : `rmm` (comptes, schéma `auth`), `rmm_console_data` et `rmm_server` (parc, schéma `rmm`). Aucun ne voit les deux schémas (constaté). Le correctif de la contre-revue est intégré (`23860b33`) | Clôture de l'issue. Le compte d'exécution reste celui des migrations : `rmm_server` et `rmm_console_data` peuvent modifier la structure du schéma `rmm`, journal d'audit compris ([ADR 0031](../../adr/0031-roles-postgresql-console-et-serveur.md)) |
| [#23](https://github.com/pulsemyit/Palmi/issues/23), fermée | HSTS, interdiction de cadre, `nosniff`, `Referrer-Policy` et CSP partielle sur la console et l'API (constaté). Une URL publique en `http://` est refusée | Le refus **n'arrête pas** la console : elle démarre, affiche `/login`, puis répond 500 à toute route d'authentification (constaté). Pas de restriction des scripts dans la CSP |
| [#36](https://github.com/pulsemyit/Palmi/issues/36), fermée | Sept services sans capacité superflue, sans gain de privilège, racine en lecture seule, mémoire et processus bornés ; démarrage, migrations, amorçage et redémarrage de l'hôte passent sous ce profil (constaté) | Caddy tourne sous le compte root de son conteneur, avec la seule capacité `NET_BIND_SERVICE`. Émission ACME et restauration non rejouées sous ce profil |
| [#37](https://github.com/pulsemyit/Palmi/issues/37), fermée | `.env`, ses copies, `amorcage/` et les sauvegardes n'entrent pas dans le contexte de construction de Caddy (constaté avec des secrets factices) | — |

## 4. Recevoir et vérifier les fournitures

1. Comparer la version, le commit et les empreintes reçus à ceux du [manifeste](13-manifeste-evaluation.json),
   obtenu par un autre canal. Pour un paquet de livraison, contrôler son contenu avec l'empreinte de `SHA256SUMS`
   reçue par un autre canal ([`release.md` § 6](../../exploitation/release.md)). **À compléter** : aucun paquet candidat
   n'existe encore, et le paquet n'est pas signé ([10](10-configuration-et-livraison.md) § 11,
   [#75](https://github.com/pulsemyit/Palmi/issues/75)).
2. Mettre en place les sources et les images, sous le compte d'exploitation, par **une** des deux voies.

   **Voie A — depuis le paquet remis** (celle de l'essai par un tiers) :

   ```bash
   cd <dossier du paquet>
   sha256sum SHA256SUMS                           # égal à l'empreinte reçue par un autre canal
   sha256sum --quiet -c SHA256SUMS                # aucune ligne
   git get-tar-commit-id < sources/source.tar     # égal au commit du manifeste
   sudo install -d -o "$(id -un)" -g "$(id -gn)" /opt/rmm
   tar -xf sources/source.tar -C /opt/rmm --strip-components=1
   docker info --format '{{.DriverStatus}}'       # doit citer io.containerd.snapshotter.v1
   champ() { sed -n "s/.*\"$2\": *\"\([^\"]*\)\".*/\1/p" "images/$1/origine.json"; }
   for i in rmm-server rmm-console rmm-caddy; do
     docker load -qi "images/$i/image.tar"
     docker tag "$(champ $i digest)" "$(champ $i repository):$(champ $i tag)"
     docker image inspect --format '{{.Id}}' "$(champ $i repository)@$(champ $i digest)"   # égal à l'empreinte
   done
   ```

   L'image chargée n'a pas de nom : sans `docker tag`, la pile ne la trouve pas. Cette voie exige le magasin
   d'images **containerd**, celui d'une installation neuve de Docker 29 : c'est le seul essayé. S'il n'est pas
   cité, prendre les images par la voie B.

   **L'image PostgreSQL n'est pas dans le paquet** : au premier démarrage, elle vient de Docker Hub, par
   l'empreinte écrite dans `docker-compose.yml`. L'hôte doit donc joindre ce registre (§ 10).

   Pour relire plus tard les fichiers livrés (il n'y a pas de clone git, N13 ne compare rien, § 7.0) :

   ```bash
   cd /opt/rmm && LC_ALL=C tar -df <dossier du paquet>/sources/source.tar --strip-components=1 2>&1 \
     | grep -vE ': (Uid|Gid) differs$|^tar: : Warning'      # aucune ligne : rien de modifié ni de supprimé
   ```

   **Voie B — depuis le dépôt et le registre publics** :

   ```bash
   sudo install -d -o "$(id -un)" -g "$(id -gn)" /opt/rmm
   git clone --depth 1 --branch v<version> https://github.com/pulsemyit/Palmi.git /opt/rmm
   git -C /opt/rmm rev-parse HEAD          # égal au commit du manifeste
   git -C /opt/rmm status --porcelain      # aucune ligne
   ```

   Les images sont alors tirées au § 6.

Ne pas utiliser `deploy/install.sh install` pour ce profil : il démarre la pile **avant** que la liste d'IP
soit renseignée et désigne les images par leur tag. Relancé plus tard, il remplacerait les empreintes de
`.env` par des tags. Seule sa commande `check` sert ici (§ 7).

## 5. Configurer avant le premier démarrage

```bash
cd /opt/rmm/deploy/compose
cp .env.cspn.example .env && chmod 600 .env
"${EDITOR:-vi}" .env          # chaque valeur « À REMPLACER »
./generate-secrets.sh         # remplit les cinq secrets vides, sans les afficher
```

| Valeur | Obligatoire | Règle |
| --- | --- | --- |
| `RMM_DOMAIN` | oui | domaine de l'instance ; l'URL de la console en découle, en HTTPS |
| `RMM_CONSOLE_ALLOWED_CIDRS` | oui | réseaux d'administration, **séparés par des espaces**. Vide = ouvert à tous |
| `RMM_SERVER_IMAGE`, `RMM_CONSOLE_IMAGE`, `RMM_CADDY_IMAGE` | oui | nom de l'image suivi de `@sha256:` et de l'empreinte approuvée, sans tag |
| cinq secrets | oui | générés sur l'hôte, jamais repris d'une autre instance |
| `SMTP_*` | oui | relais maîtrisé par l'exploitant, connexion chiffrée |
| `RMM_AUDIT_RETENTION_DAYS` | oui | durée décidée par l'exploitant (365 par défaut) |
| options hors profil | — | laissées vides |

**Proxy de confiance.** Il n'est pas réglable dans `.env` : `docker-compose.yml` le fixe aux deux adresses
internes de Caddy. Ajouter `RMM_TRUSTED_PROXIES` à `.env` n'a aucun effet (constaté). Ne pas modifier
`docker-compose.yml` ni ajouter de surcharge.

**Métriques.** Le modèle les coupe. Si l'exploitant les veut, il supprime la ligne `RMM_METRICS_LISTEN=` :
elles sont alors servies sur le seul réseau interne, sans authentification. L'exemple Prometheus du dépôt
cite une image sans version : il est hors profil.

## 6. Démarrer et amorcer

Contrôler d'abord la configuration écrite (§ 7.0) : elle se corrige avant que la console soit exposée.

```bash
sh ../install.sh check --profil cspn --lang fr   # « aucun écart refusé »
docker compose pull rmm-server console caddy   # voie B seulement ; voie A : images déjà chargées (§ 4)
docker compose up -d --no-build          # jamais « build » : il remplacerait les images approuvées
docker compose exec -T caddy wget -qO- http://rmm-server:8080/readyz </dev/null      # « prêt »
```

Créer le premier administrateur, nominatif, et les organisations :

```bash
mkdir -m 700 amorcage
cp amorcage.example.yml amorcage/amorcage.yml && chmod 600 amorcage/amorcage.yml
"${EDITOR:-vi}" amorcage/amorcage.yml    # aucun mot de passe ici, seulement leur source
read -rs MDP_ADMIN                       # saisie sans écho (bash)
printf '%s' "$MDP_ADMIN" | docker compose run --rm -T --user "$(id -u):$(id -g)" \
  console-admin bootstrap --config /amorcage/amorcage.yml
unset MDP_ADMIN
```

Ensuite, dans l'ordre : se connecter depuis un réseau autorisé, activer la double authentification,
transmettre les mots de passe générés par un canal sûr, utiliser les jetons, puis effacer les fichiers
`amorcage/mdp-*` et `amorcage/jeton-*`. La double authentification n'est pas imposée par le produit : la
politique relève de [#68](https://github.com/pulsemyit/Palmi/issues/68), les comptes et habilitations du
[guide d'administration](07-administration-utilisation.md).

**Agent Windows — à compléter.** Installation, contrôle du compte de service, des permissions et de
l'effacement du jeton n'ont pas été rejoués pour cette révision
([procédure générale](../../exploitation/binaires-agent.md)). L'empreinte à épingler se lit sur le serveur
et se transmet par un canal de confiance :

```bash
docker compose exec -T rmm-server /usr/local/bin/rmm-server cert-fingerprint </dev/null
```

## 7. Contrôler la conformité

À jouer après l'installation, puis après chaque changement de `.env`, de version ou d'hôte. Les commandes
n'affichent aucun secret ; `docker compose config` et `docker inspect`, sans filtre, en affichent : ne jamais
joindre leur sortie complète.

### 7.0 Contrôle automatique de la configuration

```bash
sh /opt/rmm/deploy/install.sh check --profil cspn --lang fr
```

La commande applique les règles N1 à N16 du § 8 à la configuration effective, puis vérifie que les conteneurs en
marche ont bien ces réglages : un `.env` corrigé sans relance de la pile est signalé. Elle s'emploie aussi avant le
premier démarrage. Code 0 : aucun écart refusé, alertes éventuelles à justifier au procès-verbal. Code 1 : au moins
un écart refusé, ou configuration illisible.

**Ce qu'elle ne fait pas.** Elle ne modifie rien, **n'empêche pas** une instance non conforme de démarrer et n'active
aucun mode certifié. Elle ne voit ni l'hôte, ni le réseau, ni l'agent, et ne compare pas les empreintes au
manifeste : les § 7.1 à 7.3 restent à jouer. Elle ne remplace pas non plus `install.sh check` seul, qui contrôle la
santé.

**Version.** L'option est postérieure à la 0.17.20 : avec cette version, jouer le § 7.1 et relire le § 8 à la main.

### 7.1 Sur l'hôte

```bash
cd /opt/rmm/deploy/compose
# A. fichiers : 600 et 700, compte d'exploitation
stat -c '%a %U %n' .env amorcage
# B. valeurs effectives
docker compose config | grep -E 'RMM_TRUSTED_PROXIES|RMM_PROXY_ALLOWED_IPS|RMM_CONSOLE_ALLOWED_CIDRS|BETTER_AUTH_URL|RMM_MCP_RESOURCE|RMM_MCP_PUBLIC_PATHS|RMM_HOSTING_MODE|RMM_SIGNUP_MODE|NUXT_PUBLIC_FEEDBACK_ENDPOINT|RMM_METRICS_LISTEN|published:' | sort -u
docker compose config --images | sort -u
# C. ports à l'écoute
sudo ss -Hltnu | awk '{print $1, $5}' | sort -u
# D. compte et restrictions de chaque conteneur
for c in $(docker compose ps -aq); do docker inspect "$c" --format '{{index .Config.Labels "com.docker.compose.service"}} compte={{.Config.User}} lecture-seule={{.HostConfig.ReadonlyRootfs}} retirées={{.HostConfig.CapDrop}} ajoutées={{.HostConfig.CapAdd}} {{.HostConfig.SecurityOpt}} processus={{.HostConfig.PidsLimit}} mémoire={{.HostConfig.Memory}}'; done
# E. rôles PostgreSQL, puis comptes de la console (sous `rmm`, propriétaire de auth, jamais sous `postgres`)
sql() { docker compose exec -T -e PGOPTIONS='-c search_path=pg_catalog' db psql -U rmm -d rmm -Atc "$1" </dev/null; }
sql "select rolname, rolcanlogin, rolsuper from pg_roles where rolname !~ '^pg_' order by 1"
sql "select r, n, has_schema_privilege(r, n, 'USAGE') from unnest(array['rmm','rmm_console_data','rmm_server']) r, unnest(array['auth','rmm']) n order by 1, 2"
sql 'select email, role from auth."user" order by 1'
# F. santé
sh ../install.sh check --lang fr
```

| Contrôle | Attendu |
| --- | --- |
| A | `600` et `700`, au nom du compte d'exploitation |
| B, proxy de confiance | `172.30.0.10/32,fd72:6d6d:0:0::10/128` et rien d'autre (préfixes par défaut) |
| B, liste d'IP | `RMM_PROXY_ALLOWED_IPS` = votre liste, sans `0.0.0.0/0` ni `::/0` ; la variante de la console y ajoute les seules adresses internes de `rmm-server` (`.30`, `::30`) |
| B, options | URL en `https://`, mode `self-hosted`, inscription `invitation`, MCP et feedback vides, ports publiés 80 et 443 seulement |
| B, images | les quatre images portent l'empreinte approuvée |
| C | SSH, 80 et 443 ; les autres écoutes sont sur la boucle locale (ou le client DHCP) |
| D | `retirées=[ALL]`, `lecture-seule=true`, `no-new-privileges` partout ; 65532 pour `rmm-server` et la console ; compte vide pour `db` (passe à `postgres`) et `caddy` (root sans autre capacité que `NET_BIND_SERVICE`) |
| E, rôles | seul `postgres` est superutilisateur ; `rmm` ne voit que `auth`, les deux autres que `rmm` |
| E, comptes | seulement vos comptes nominatifs, **aucune** adresse en `.test` (comptes de développement) |
| F | `santé : OK` ; 403 sur la console est normal si l'hôte n'est pas dans la liste |

L'amorçage de développement refuse de tourner sur l'image de production (constaté) ; il n'est accessible que
par la surcharge `docker-compose.local.yml`, interdite ici.

### 7.2 Depuis l'extérieur

Depuis une machine d'un réseau **autorisé**, puis d'un réseau **interdit**, en IPv4 et en IPv6 :

```bash
nmap -Pn -p- <adresse de l'hôte>                    # 80 et 443 (SSH si ce réseau y a droit) ; -6 en IPv6
curl -s -o /dev/null -w '%{http_code}\n' https://console.<domaine>/login
curl -s -o /dev/null -w '%{http_code}\n' -H 'X-Forwarded-For: <adresse autorisée>' https://console.<domaine>/login
```

| Requête | Réseau autorisé | Réseau interdit |
| --- | --- | --- |
| `/login` | 200 | 403 |
| `/login` avec un `X-Forwarded-For` qui prétend être autorisé | 200 | **403** |
| `/api/v1/machines` sans session | 401 | 403 |
| `/mcp`, `/api/auth/oauth2/register` | 404 | 403 |
| `/d/<32 caractères>`, `/api/auth/stripe/webhook`, `/api/public/lead` | 200, 404, 503 | **200, 404, 503** : voir ci-dessous |
| `agents.<domaine>:443` | certificat de `rmm-server` | le même : ce nom est ouvert à toute adresse, l'agent s'authentifie |

**Exemptions permanentes.** Même avec toutes les options vides, ces trois chemins et les ressources statiques
(`/_nuxt/*`, `/fonts/*`, `/brand/*`, icônes, `/email/rmm-hub.png`) échappent à la liste d'IP. Le webhook et le
formulaire répondent qu'ils sont inactifs ; la page `/d/…` s'affiche sans donnée. Leur retrait dans
le profil certifié relève de [#65](https://github.com/pulsemyit/Palmi/issues/65) et **n'est pas développé** (§ 9).

Relire ensuite les adresses vues par Caddy : `docker compose logs caddy | grep -o '"remote_ip":"[^"]*"' | sort | uniq -c`
doit montrer les adresses des deux machines. Les passerelles internes (`172.30.0.1`, `fd72:6d6d::1`) ne doivent
apparaître que pour les requêtes lancées depuis l'hôte lui-même, comme celles de `install.sh check` (constaté) :
c'est pourquoi la liste ne doit jamais couvrir le réseau interne (§ 8, N3).

### 7.3 Secrets

Avec les secrets de l'instance de test, jamais ceux d'une production :

```bash
umask 077; secrets=$(mktemp)
grep -E '^(POSTGRES_SUPERUSER_PASSWORD|RMM_DB[A-Z_]*PASSWORD|BETTER_AUTH_SECRET)=.' .env | cut -d= -f2- > "$secrets"
grep -c . "$secrets"                                                # 5 : la recherche a de quoi chercher
docker compose logs --no-log-prefix 2>&1 | grep -cFf "$secrets"     # 0
sudo cat /proc/[0-9]*/cmdline | tr '\0' ' ' | grep -cFf "$secrets"  # 0
for i in $(docker compose config --images | sort -u); do { docker image inspect "$i"; docker history --no-trunc "$i"; } | grep -cFf "$secrets"; done   # 0 partout
rm -f "$secrets"
```

Les secrets restent lisibles dans l'environnement des conteneurs (`docker inspect`) par root et par le groupe
`docker` : c'est une propriété de la pile, à prendre en compte dans les hypothèses sur l'administrateur de
l'hôte.

## 8. Combinaisons non admises

Comportement du produit constaté en 0.17.20. Au démarrage, il n'alerte pas sur les lignes « accepté » : seul le
contrôle du § 7 les détecte. La colonne « Verdict » est celle de `install.sh check --profil cspn`.

| N° | Combinaison | Ce que fait le produit | Verdict |
| --- | --- | --- | --- |
| N1 | Liste d'IP vide | **accepté en silence**, console ouverte à toute adresse | refus |
| N2 | Liste contenant `0.0.0.0/0`, `::/0` ou une plage plus large que /8 en IPv4 ou /16 en IPv6 | **accepté en silence**, console ouverte | refus |
| N3 | Liste recouvrant le réseau interne de la pile (par exemple `172.16.0.0/12`) | accepté en silence (lecture du code) | refus |
| N4 | Liste séparée par des virgules | Caddy ne démarre pas : console **et** agents injoignables | refus |
| N5 | Plage invalide, ou IPv4 écrite en IPv6 (`::ffff:…`) | plage invalide : Caddy et la console ne démarrent pas | refus |
| N6 | `RMM_CONSOLE_URL` en `http://` | la console démarre, authentification en erreur 500 | refus |
| N7 | `RMM_MCP_RESOURCE` renseignée | MCP servi, ses points publics échappent à la liste d'IP | refus |
| N8 | `RMM_HOSTING_MODE=hosted` | sans Stripe, la console ne démarre pas ; avec, facturation active | refus |
| N9 | `STRIPE_*` en auto-hébergement | ignoré, sans arrêt | alerte |
| N10 | Feedback Hub, onboarding, formulaires du site ou inscription libre renseignés | script tiers ou appels sortants possibles | refus |
| N11 | Autre fichier Compose (`docker-compose.local.yml`, `docker-compose.override.yml`, `COMPOSE_FILE`…) ou port publié en plus | la surcharge locale publie 8443 et permet les comptes de développement | refus |
| N12 | Image désignée par un tag, ou construite sur place | accepté | refus |
| N13 | Proxy de confiance différent des adresses de Caddy, ou fichier livré modifié sous `deploy/` | accepté | refus ; alerte si la comparaison avec Git est impossible |
| N14 | `.env` lisible par d'autres comptes, `amorcage/` ouvert | accepté | refus |
| N15 | Fichiers de mot de passe ou de jeton restés dans `amorcage/` | accepté | alerte |
| N16 | `RMM_RETENTION_DRY_RUN=true`, `RMM_LOG` plus bavard que `info` | accepté | alerte |

## 9. Décisions prises, effet non développé

Trois décisions de l'éditeur, transmises par le pilote Sève le 24 décembre 2026. Les deux premières **n'ont encore
aucun effet dans le produit** : ne rien configurer en les supposant actives.

| Sujet | Décision | État dans le code |
| --- | --- | --- |
| Profil certifié, [#65](https://github.com/pulsemyit/Palmi/issues/65) | Un profil d'instance activé explicitement ; fonctions de l'offre hébergée toutes exclues ; règles d'activation et de sortie retenues | **Rien** : aucune variable de profil n'est lue, et les exemptions du § 7.2 demeurent |
| Mise à jour automatique de l'agent, DS-06, [#63](https://github.com/pulsemyit/Palmi/issues/63) | Un réglage de l'agent qui refuse la mise à jour, et le retrait des routes côté serveur | **Rien** : la mise à jour automatique n'est pas désactivable |
| Contrôle de la configuration | Une option de `install.sh check` qui signale les écarts sans empêcher le démarrage | Développé (§ 7.0) |

## 10. À compléter

| Point | Attendu de |
| --- | --- |
| Activer le profil certifié et couper la mise à jour de l'agent : procédure à écrire une fois le § 9 développé | #65 et #63 |
| La console propose-t-elle encore l'installeur Windows dans ce profil ? **Non tranché** | l'éditeur |
| Versions exactes d'OS, navigateur, Windows ; version et empreintes candidates | l'éditeur, au gel |
| Image PostgreSQL absente du paquet de livraison : l'y ajouter, ou garder Docker Hub comme source déclarée. **Non tranché** | l'éditeur, [#79](https://github.com/pulsemyit/Palmi/issues/79) |
| Signature du paquet de livraison : choix ouvert ([10](10-configuration-et-livraison.md) § 11) | l'éditeur, [#75](https://github.com/pulsemyit/Palmi/issues/75) |

## 11. Exploiter ensuite

- **Sauvegarde et reprise** : [`sauvegarde.md`](../../exploitation/sauvegarde.md). Conserver hors du serveur les
  clés privées de déchiffrement et la copie de confiance de la clé de signature. Restaurer le matériel
  cryptographique avant le premier démarrage de `rmm-server`. Après une restauration, l'instance est revenue à
  la date de la sauvegarde : refaire les retraits et révocations faits depuis **avant** de basculer le DNS, d'après
  le registre d'exploitation ([07](07-administration-utilisation.md) § 9 et § 10).
- **Mise à jour** : `install.sh update` refuse une instance dont les images sont désignées par empreinte
  (constaté, code 5, rien n'est modifié). Sauvegarder, se placer au tag approuvé, lancer
  `./generate-secrets.sh`, remplacer les trois empreintes, puis
  `docker compose pull rmm-server console caddy && docker compose up -d --no-build`, et rejouer le § 7.
  Depuis un paquet : refaire la voie A du § 4 au lieu du tag et du `pull`. Une empreinte fausse fait échouer le
  `pull` et le `up` sans arrêter la version en place (constaté). Retour arrière : `sauvegarde.md` § 8.
- **Verrouillage par la liste d'IP** : [`installation.md` § 11](../../exploitation/installation.md). Ne pas la
  vider : corriger la plage.
- **Fin du banc** : révoquer les jetons, désinstaller les agents, puis `docker compose down -v`, qui
  **détruit définitivement** les données, et effacer `.env` et `amorcage/`.

## 12. Procès-verbal

Pour l'essai complet par un tiers (installation, sauvegarde, restauration, reprise), le protocole et le
procès-verbal à remplir sont dans le [document 21](21-essai-installation-et-reprise.md).

Consigner : installateur et relecteur, dates, commit, empreintes, versions de l'hôte, sortie des contrôles du
§ 7, écarts et exceptions, configuration expurgée (`.env` sans aucune valeur secrète) et son empreinte. La
fiche à remplir par le relecteur extérieur est à la fin de la
[recette](../../recette/installation-profil-cspn.md#fiche-du-relecteur-extérieur). Les secrets de test passent
par un canal séparé.
