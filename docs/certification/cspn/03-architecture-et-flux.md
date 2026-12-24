# Architecture, interfaces et frontières de confiance

| Métadonnée | Valeur |
| --- | --- |
| Référence documentaire | RMM-CSPN-ARC-001 |
| Révision | 0.1 — description du code et proposition de configuration |
| Date | 4 décembre 2026 |
| Produit | PROJET-RMM, version déclarée `0.9.0` |
| Révision source | `1bdb78cfc7ba27d708d3f8c014b803f89af57077` |
| Base de lecture | Sources Rust/TypeScript, pile Compose, CDC et ADR du dépôt |
| Validation | Revue statique ; aucun test fonctionnel exécuté dans cette préparation |
| Responsable à désigner | Architecte produit et responsable de l'exploitation |

## 1. Objet et statut du périmètre

Ce document décrit l'architecture présente au commit indiqué. Les mentions **proposition** indiquent une décision de préparation à approuver ; elles ne décrivent pas une protection déjà livrée. L'inclusion des composants dans la cible de sécurité, le traitement des dépendances et la représentativité de la configuration seront arrêtés avec le CESTI et le CCN. Le [référentiel de préparation](01-referentiel-et-livrables.md) explique cette démarche.

**Configuration candidate proposée :** une instance auto-hébergée sur un hôte serveur administré, la pile Compose du dépôt, un navigateur opérateur et des agents Windows x64. L'édition et le build de Windows, la distribution et le noyau du serveur, Docker/Compose, les navigateurs, les ressources et les versions exactes des images restent à figer dans la fiche de configuration. Le cloisonnement entre plusieurs organisations fait partie des mécanismes à éprouver, même lorsque la recette utilise une seule instance.

Le candidat doit couvrir les fonctions effectivement retenues : enrôlement et inventaire, authentification des opérateurs et agents, habilitations, séparation des organisations, opérations distantes, journalisation et administration. Une sélection plus étroite des opérations distantes n'est recevable que si les fonctions exclues sont réellement inaccessibles dans la configuration livrée et si leur code présent ne fragilise pas les fonctions retenues.

**Extensions proposées hors de la première configuration :** agents Linux/macOS/Android, intégration MCP/IA, facturation Stripe et script de feedback externe. Ce classement est une proposition de cadrage. Il ne prouve ni leur désactivation complète, ni leur exclusion de l'analyse de surface exposée. En particulier, l'absence de `RMM_MCP_RESOURCE` coupe le routeur MCP Rust et les exemptions de proxy, mais le fournisseur OAuth est encore déclaré dans la configuration Better Auth ; les routes publiques Android sont également présentes dans le routage. Ces surfaces nécessitent une décision et une preuve de fermeture si elles sont exclues [S2, S3, S5].

## 2. Décomposition des composants

| Composant | Rôle observé | Interface ou dépendance principale |
| --- | --- | --- |
| Navigateur opérateur | Application Nuxt sans rendu serveur ; affichage du parc, administration et contrôle distant | HTTPS console, API JSON, WebSocket de relais, événements de progression |
| Caddy avec module `layer4` | Point d'entrée publié ; aiguillage par SNI ; terminaison TLS du plan opérateur ; première liste d'IP | TCP 80/443 ; routage vers serveur Rust et Nitro |
| Console Nitro / Better Auth | Comptes, sessions web, organisations, rôles, invitations, TOTP ; émission de JWT API ; fournisseur OAuth optionnel du point de vue du produit | HTTP interne 3000 ; PostgreSQL `auth` ; lectures et écritures ciblées dans `rmm` ; SMTP |
| Binaire `rmm-server` | Assemble les services Rust dans un processus : gateway, API, relay et tasks | Écouteurs agents 8443, opérateurs 8080, métriques optionnelles 9464 |
| `server-auth` | Vérifie les jetons API et MCP avec les clés publiques JWKS | Fetch JWKS et cache mémoire |
| `server-core` | Modèle métier, portées d'organisation, matrice de capacités, dépôts SQL et audit | PostgreSQL, schéma `rmm` |
| `server-gateway` | Canal de contrôle agents et routage des messages vers l'agent connecté | WebSocket TLS du plan agent ; identité applicative de l'agent |
| `server-relay` | Sessions terminal, bureau et transferts de fichiers ; quotas ; enregistrements terminaux | Une jambe agent et une ou plusieurs jambes spectateurs |
| `server-tasks` | Planification des déploiements, remise d'ordres, dépôt de paquets et purges de rétention | Base, hub agents, volume de paquets |
| PostgreSQL | Comptes, sessions, organisations, inventaire, paramètres, demandes et traces | TCP 5432 interne ; rôle applicatif partagé dans le Compose actuel |
| Agent Windows et auxiliaires | Service privilégié sur le poste ; exécution des actions autorisées ; interaction avec les sessions utilisateur | Connexions sortantes au plan agent ; interfaces locales décrites dans le dossier cryptographique et les guides agent |
| CLI `console-admin` | Amorçage et administration d'urgence de l'instance | Accès direct à PostgreSQL ; service Compose du profil `admin`, non démarré par `up` |

Sources : [S1, S2, S4, S5, S6]. La séparation en crates est une séparation de responsabilités dans le code. Dans le déploiement décrit, elle n'est pas une isolation de processus entre les quatre services Rust.

## 3. Topologie et relations de confiance

```mermaid
flowchart TD
  subgraph Externe["Réseaux des utilisateurs et agents"]
    N["Navigateur opérateur"]
    A["Agent Windows"]
    IA["Client MCP externe, optionnel"]
  end
  subgraph Instance["Hôte serveur administré — pile Compose"]
    C["Caddy :443"]
    W["Console Nitro :3000"]
    R["rmm-server :8080 et :8443"]
    D["PostgreSQL :5432 — auth et rmm"]
  end
  N -->|"HTTPS / WSS opérateur"| C
  A -->|"TLS agent traversant Caddy"| C
  IA -->|"HTTPS /mcp et OAuth si retenus"| C
  C -->|"HTTP interne console"| W
  C -->|"HTTP API ou TCP TLS agent"| R
  R -->|"HTTP interne JWKS"| W
  W -->|"SQL"| D
  R -->|"SQL"| D
```

Le serveur Rust termine le TLS du plan agent : Caddy transmet les octets TLS sans les déchiffrer pour ce SNI. Caddy termine le TLS du navigateur, puis joint l'API Rust et Nitro en HTTP sur le réseau interne Compose. Le JWKS est également téléchargé en HTTP interne (`http://console:3000/api/auth/jwks`). L'intégrité de ce réseau et des conteneurs appartient donc aux hypothèses de confiance de cette configuration [S2, S3].

Les communications de relais sont protégées sur les transports externes. Le serveur a accès aux données après terminaison TLS et traite notamment le contenu des terminaux. L'architecture ne revendique pas de chiffrement applicatif de bout en bout qui rendrait ces données inaccessibles au serveur. L'inventaire exact des mécanismes se trouve dans [le dossier cryptographique](04-mecanismes-cryptographiques.md).

### Frontières à matérialiser dans la recette

| Frontière | Données et décision de sécurité | Hypothèse ou preuve attendue |
| --- | --- | --- |
| Internet → plan opérateur | Cookies, mots de passe, TOTP, JWT, opérations distantes | Certificat HTTPS, résolution IP fiable, listes d'IP, limites HTTP, contrôles d'authentification ; capture de la configuration effective |
| Internet → plan agent | Enrôlement, identité de l'agent, ordres, résultats et flux de relais | TLS et épinglage, challenge applicatif, limitation et révocation ; recette sur binaire Windows installé |
| Proxy → services internes | Identité réseau transmise par en-tête, session web, JWKS | Caddy seul proxy de confiance ; aucun accès externe direct aux ports internes ; protection du réseau Compose |
| Session opérateur → API Rust | Rôle global, rôle d'organisation, organisation active, fraîcheur de connexion | Vérification JWT et capacités côté serveur, refus des rôles inconnus, règles de révocation documentées |
| Organisation A → organisation B | Machines, scripts, paquets, résultats, audit, transferts d'appartenance | Filtrage SQL et tests négatifs sur ressources et transitions ; C3 seul n'est pas une preuve de tous les cycles de vie |
| Service agent → session Windows | Exécution privilégiée, session interactive, bureau, fichiers locaux | ACL des interfaces locales, authentification des auxiliaires, séparation SYSTEM/utilisateur ; tests sur OS et profils retenus |
| Code produit → base et volumes | Clés, jetons, rôles, commandes, données clients, traces | Permissions effectives, sauvegarde/restauration, séparation des secrets, maîtrise de l'administration hôte |
| Client OAuth externe → organisation | Données du parc, demandes d'actions, images et entrées bureau | Option d'extension : scopes, orgs, client autorisé, validation humaine et fermeture ; revue spécifique si incluse |

L'exploitant hôte, l'administrateur de base, les personnes contrôlant la livraison et les détenteurs des sauvegardes peuvent influencer des données de sécurité. Ils doivent être identifiés comme acteurs de confiance ou faire l'objet de mécanismes supplémentaires. Le journal applicatif ne rend pas les opérations d'un administrateur de base techniquement impossibles.

## 4. Inventaire des flux

Ports du Compose de référence ; les valeurs reconfigurables doivent être reprises dans la fiche de recette. Aucun contenu secret ni domaine réel n'est requis dans cette version publique.

| ID | Source → destination | Protocole / port | Objet, authentification et exposition |
| --- | --- | --- | --- |
| F01 | Navigateur → Caddy | HTTPS / WSS, TCP 443 | Console, `/api/auth/*`, `/api/v1/*` ; cookie Better Auth et JWT suivant l'interface ; liste d'IP globale et contrôles applicatifs |
| F02 | Client HTTP → Caddy | HTTP, TCP 80 | Point d'entrée du déploiement Caddy ; vérifier redirection HTTPS et besoins ACME dans la configuration retenue |
| F03 | Agent → Caddy → Rust | WSS / HTTPS, externe 443 → interne 8443 | SNI agents ; TCP transmis sans terminaison TLS par Caddy ; `/agent`, `/relay`, téléchargements du plan agent ; mécanisme d'identité ou jeton propre à chaque route |
| F04 | Caddy → Nitro | HTTP, TCP 3000 | Console et Better Auth ; en-tête d'IP écrasé par Caddy ; port non publié |
| F05 | Caddy → API Rust | HTTP / WebSocket interne, TCP 8080 | `/api/v1/*` et `/mcp` si configuré ; JWT vérifié par Rust ; port non publié |
| F06 | Rust → Nitro | HTTP, TCP 3000 | `GET /api/auth/jwks` ; clés publiques, mais intégrité essentielle ; transport interne de confiance |
| F07 | Nitro / Rust / CLI → PostgreSQL | SQL, TCP 5432 | Schémas `auth` et `rmm` ; mot de passe applicatif ; rôle `rmm` commun dans la pile actuelle ; absence de port publié |
| F08 | Collecteur interne → Rust | HTTP, TCP 9464 | `/metrics` optionnel ; activé sur l'adresse interne du conteneur par défaut Compose, désactivé par défaut du binaire ; aucune route Caddy prévue |
| F09 | Nitro → relais SMTP | SMTP, port configurable | Invitations, vérifications et réinitialisations ; hôte, port, authentification et TLS à figer ; SMTP est une dépendance de confiance pour la délivrance des liens |
| F10 | CLI → PostgreSQL | SQL interne | Amorçage et récupération administrative ; ne traverse ni Caddy ni les listes d'IP opérateur ; accès à réserver à l'exploitant |
| F11 | Client MCP → Caddy / Nitro / Rust | HTTPS, TCP 443 | Extension : OAuth, métadonnées et `/mcp` ; JWT d'accès distinct, scopes, consentement et activation par organisation |
| F12 | Services tiers / navigateur → intégrations | HTTPS configurable | Stripe et feedback, s'ils sont configurés ; flux et domaines à ajouter au schéma si inclus |
| F13 | Lecteur externe → page Android | HTTPS, TCP 443 | Extension : `/d/<id>`, API de page publique et lien APK ; routes expressément exemptées des listes d'IP du proxy |

Sources : [S2, S3, S4]. Le plan agent n'est pas le routeur API opérateur. Les sondes `/healthz` et `/readyz` se trouvent sur l'écouteur opérateur interne ; leur publication extérieure doit être vérifiée dans la configuration réellement livrée [S4].

Dans le Compose courant, le réseau est en double pile et vaut par défaut `172.30.0.0/24` et `fd72:6d6d:0:0::/64` (ULA) : Caddy `.10` et `::10`, PostgreSQL `.20` et `::20`, Rust `.30` et `::30`, console `.40` et `::40`. Seules les deux adresses de Caddy (`.10/32` et `::10/128`) sont déclarées proxys de confiance ; un client IPv6 arrive à Caddy avec son adresse réelle (NAT `ip6tables` de Docker, issue #9). Les adresses effectives peuvent changer par configuration. Une liste d'IP globale vide équivaut à une absence de restriction ; le profil candidat doit fixer explicitement la valeur retenue [S2].

## 5. Chemins d'authentification et d'autorisation

### 5.1 Opérateur humain

La console utilise Better Auth `1.7.28` avec mot de passe d'au moins 12 caractères, invitations, TOTP et fonctions d'administration. La configuration exige une adresse vérifiée ; la preuve de possession associée à l'inscription par invitation fait déjà l'objet du suivi de sécurité #8. TOTP est présent, mais aucune politique générale imposant son activation aux rôles privilégiés n'est établie par cette configuration. Une connexion récente ne doit donc pas être présentée comme une preuve systématique de second facteur [S5].

La session web est distincte du JWT utilisé par l'API Rust. Ce JWT porte notamment l'utilisateur, l'organisation active, le rôle d'organisation, le rôle global et `auth_time`. Sa durée déclarée est de 300 secondes. Le rôle d'organisation est relu lors de son émission, puis consommé depuis les revendications signées côté Rust. Le code documente une fenêtre de droits résiduels jusqu'à l'expiration du jeton après retrait ou rétrogradation. Le vérificateur utilise une tolérance d'horloge de 10 secondes et refuse tout jeton d'une durée supérieure à 300 secondes, ou sans date d'émission [S5, S7].

Sur une requête API, la chaîne principale est la suivante : résolution de l'IP à partir du pair et des proxys autorisés ; vérification du JWT ; extraction de l'organisation et du rôle connu ; construction d'une `OrgScope` ; relecture de la liste d'IP de l'organisation et des fonctionnalités ; contrôle de capacité `Need<…>` ; accès aux données sous portée d'organisation. Cette chaîne décrit la requête ; les sessions longues doivent disposer d'une politique distincte de fermeture et de réauthentification [S7].

Les jetons API et les jetons OAuth MCP sont séparés par leurs contrats de type et d'audience. Le cache JWKS a un cycle de 300 secondes et limite les rafraîchissements forcés pour clé inconnue. Si le JWKS n'est plus lisible, les clés connues servent au plus 15 minutes après la dernière lecture réussie, puis les requêtes sont refusées. Les clés tournent tous les 90 jours avec un jour de recouvrement ; une révocation d'urgence vide les caches par `SIGHUP` sans couper les agents. Une session du relais ouverte avec une clé révoquée se ferme à l'échéance de son jeton ([ADR 0040](../../adr/0040-rotation-et-revocation-des-cles-de-jetons.md)) [S7].

### 5.2 Matrice de capacités de l'organisation

La matrice suivante reprend `server-core/src/authz.rs`. Elle présente les droits applicatifs observés, sans ajouter de segmentation par groupe de machines qui ne serait pas implémentée [S6].

| Ensemble de capacités | Propriétaire | Administrateur d'organisation | Technicien | Lecteur |
| --- | --- | --- | --- | --- |
| Voir les machines ; lire les journaux d'événements ordinaires | Oui | Oui | Oui | Oui |
| Exécuter des commandes ; terminal ; bureau ; transferts de fichiers | Oui | Oui | Oui | Non |
| Gérer les scripts et paquets ; installer les correctifs ; gérer l'enrôlement | Oui | Oui | Oui | Non |
| Gérer la structure du parc ; lire le journal Windows Security | Oui | Oui | Non | Non |
| Gérer les membres, listes d'IP et accès IA ; lire l'audit | Oui | Oui | Non | Non |
| Régler les fonctionnalités, enregistrements terminaux et page Android | Oui | Oui | Non | Non |
| Gérer la facturation | Oui | Non | Non | Non |

Le rôle global d'administrateur d'instance est distinct des rôles d'organisation. Il permet notamment l'administration des comptes et la création d'organisations. Il ne remplace pas automatiquement l'appartenance et la capacité requises pour une opération de parc. Les actions sous usurpation administrative doivent conserver l'identité de l'acteur réel tout au long de la chaîne, point déjà suivi par #6 [S5, S6].

**Proposition de profil :** réserver les comptes techniciens aux personnes autorisées à exécuter des actions privilégiées sur les machines de toute leur organisation ; décider de la politique MFA, des comptes de secours, de la réauthentification et du délai maximal de révocation. Ces choix restent à approuver et à implémenter lorsqu'ils dépassent les contrôles présents.

### 5.3 Agent et canaux de relais

L'agent Windows initie son canal sortant. Le plan agent utilise TLS 1.3 et l'épinglage d'un certificat ; l'identité des agents repose sur un mécanisme applicatif distinct. Il ne faut pas désigner cette architecture comme une authentification mutuelle TLS sans vérification du mécanisme effectivement utilisé. Le dossier [cryptographique](04-mecanismes-cryptographiques.md) donne les clés, algorithmes et preuves source.

Pour un terminal, un bureau ou un transfert, une requête opérateur autorisée crée ou rejoint une session. Un jeton de jambe à usage unique et à durée courte est utilisé dans le protocole du relais. Le navigateur transmet le JWT d'authentification dans un sous-protocole WebSocket `rmm.bearer.…`, puis utilise le protocole `rmm.relay.v1` ; l'authentification n'est pas portée par la chaîne de requête de l'URL. Caddy retire cet en-tête de ses journaux [S3, S8].

Les valeurs par défaut du relais comprennent : 256 sessions globales, 32 par organisation, 8 spectateurs par session, jeton de jambe valable 60 secondes, délai de première trame 10 secondes, arrivée de l'agent en 30 secondes et fermeture après 60 secondes sans spectateur. Les entrées spectateurs sont limitées en octets et en trames. Ces limites de transport ne constituent pas une durée maximale d'autorisation de l'opérateur. Les tests de révocation doivent porter sur une session déjà ouverte [S8].

### 5.4 Extension MCP et actions IA

Si cette extension est retenue, l'appelant distant est un client OAuth agissant pour une personne. Le modèle ou le service IA externe n'est pas exécuté dans `rmm-server`. Ses appels passent par une interface déterministe de contrôle des droits. L'activation de lecture, des propositions d'actions puis du dépannage visuel relève de réglages par organisation ; la portée OAuth `rmm:actions` et les capacités normales restent nécessaires pour les actions [S9].

Une proposition est conservée avec son organisation, son demandeur, son client OAuth, sa justification et les paramètres à exécuter. L'utilisateur valide dans la console. L'API exige une fraîcheur `auth_time` d'au plus 15 minutes pour cette validation ; cela décrit la fraîcheur de connexion et ne prouve pas à soi seul une MFA. Les demandes ont une échéance, les propositions sont bornées et les sessions visuelles ont une durée de 5 à 30 minutes. Le plafond de 120 appels d'outil par minute s'applique par utilisateur, tous clients confondus [S9].

**Conditions proposées avant inclusion :** prouver la liaison entre client autorisé et autorisation d'action ; assurer l'indépendance du geste humain de validation ; éprouver le retrait du consentement, la fermeture des sessions et le désarmement des fonctionnalités. Les suivis #49, #56 et #57 doivent être rapprochés de cette analyse. Déclarer l'extension hors périmètre exige aussi une preuve de fermeture des routes et de non-interférence avec le cœur retenu.

## 6. Données persistantes et traces

| Zone | Contenu observé | Conséquence pour le dossier d'exploitation |
| --- | --- | --- |
| PostgreSQL `auth` | Utilisateurs, sessions, comptes, organisations, membres, invitations et tables des plugins | Sauvegarde sensible, droits de lecture/écriture stricts, traitement des secrets et révocation |
| PostgreSQL `rmm` | Machines, inventaires, commandes et résultats, paquets et déploiements, paramètres par organisation, demandes IA et journaux | Cloisonnement, intégrité des opérations, rétention, restauration cohérente |
| `server-data` | Matériel cryptographique du serveur agent | Sauvegarde séparée et chiffrée ; gestion des détenteurs et procédure de changement d'identité |
| `packages-data` | Binaires de paquets et de livraisons gérés par le serveur | Provenance, intégrité, quotas, purge et restauration |
| `caddy-data` / `caddy-config` | État du proxy et certificats publics | Confidentialité des clés, renouvellement et récupération |
| Enregistrements de terminal | Entrées et sorties, en lots PostgreSQL | Données potentiellement très sensibles, incluant des secrets saisis ; contrôle de lecture et rétention |
| Journaux d'accès et techniques | Requêtes filtrées, échecs et événements de services | Collecte, bornes, alertes et absence de secrets ; vérification des nouveaux chemins et jetons |

Sources : [S2, S5, S10]. Le Compose utilise une même identité SQL applicative pour console et services Rust. Les schémas distincts ne sont pas, à eux seuls, une séparation de privilèges SQL. Ce durcissement est suivi par #22.

Pour les opérations Rust utilisant `WriteTx`, mutation et audit sont réunis dans une transaction. D'autres traces, notamment l'after-hook d'authentification de la console et certaines opérations distantes, suivent une autre séquence. La couverture et les comportements en cas d'échec d'écriture doivent être démontrés ; le dossier ne revendique pas une atomicité universelle [S5, S10].

Le journal d'audit est protégé contre les `UPDATE` par un déclencheur SQL ; la suppression de rétention reste possible. Il n'y a pas de preuve générale d'inaltérabilité cryptographique ou de résistance à l'administrateur de base dans ce mécanisme. Les termes « ajout seul » décrivent cette politique applicative et les droits déployés doivent la rendre effective [S10].

La rétention par défaut du Compose est de 365 jours. Le code actuel branche la purge périodique des journaux et des enregistrements de terminal sur le planificateur. Cette connexion du code ne vaut pas preuve de l'exécution périodique dans une instance donnée : conserver les résultats de la recette et les traces de purge. L'enregistrement terminal borne la sortie à 20 Mio par défaut ; les bornes d'entrée et le comportement de lecture doivent être traités dans le suivi #51 [S2, S8, S10].

## 7. Points à figer et preuves à joindre

| Point | État de cette préparation | Pièce attendue avant gel |
| --- | --- | --- |
| Assemblage du produit | Version source identifiée ; artefacts non reconstruits ici | Manifestes des images/binaires, empreintes, version, provenance et correspondance au commit |
| Configuration serveur | Compose de référence décrit | Configuration effective expurgée, réseaux, ports, dépendances et permissions |
| Windows et auxiliaires | Famille candidate proposée | Versions OS, mode d'installation, comptes de service, ACL locales, recette des sessions interactives |
| Authentification et habilitations | Contrôles présents décrits ; politique cible à approuver | Politique MFA/step-up, cycle des comptes, matrice des rôles, protocole de révocation des accès en cours |
| Cloisonnement | `OrgScope`, dépôts filtrés et tests C3 présents | Résultats au commit livré, cas de transfert/suppression/désactivation et de concurrence ; rapprochement #2, #18, #19 |
| Audit et preuve des actions | Plusieurs mécanismes d'écriture | Matrice exhaustive des événements et paramètres, succès/refus/échecs, panne de stockage, rétention ; rapprochement #6, #7, #24, #29, #55, #58 |
| Clés et jetons | Inventaire initial dans le dossier cryptographique | Procédures de rotation/révocation/restauration avec résultats de recette |
| Extensions exclues | Proposition seulement | Inventaire de routes effectives, absence de processus/flux, preuve de désactivation et analyse de non-interférence |
| Limites de ressources | Limites présentes dans plusieurs couches | Charges limites, utilisateurs concurrents, connexions incomplètes, stockage et débit ; résultats sur la configuration livrée |

Les références aux issues existantes servent à organiser la reprise du suivi. Certaines ont des correctifs visibles au commit étudié ; aucune clôture ni réussite d'un test n'est déduite d'une lecture seule. La campagne de recette doit utiliser Sève conformément à `CLAUDE.md` et joindre les identifiants de jobs, résultats, versions et journaux expurgés.

## 8. Sources du dépôt

Toutes les références ci-dessous désignent la révision source de l'en-tête. Les numéros de ligne facilitent la contre-vérification ; les mises à jour devront conserver cette traçabilité.

| Repère | Sources principales |
| --- | --- |
| S1 — produit et console | `Cargo.toml:6` ; `apps/console/package.json` ; `apps/console/nuxt.config.ts:8–19` ; `CLAUDE.md` ; `docs/CDC.md` |
| S2 — déploiement | `deploy/compose/docker-compose.yml:17–39,41–95,97–199,201–228` |
| S3 — frontières proxy | `deploy/compose/caddy/Caddyfile:23–38,41–112,114–135` |
| S4 — serveur assemblé | `crates/server/src/config.rs:6–8,61–125,344–355` ; `crates/server/src/lib.rs:104–118,121–153,265–283` |
| S5 — identité et console | `apps/console/server/lib/auth.ts:38–61,79–85,154–175,304–330,340–448,451–619` ; `apps/console/server/lib/db.ts:1–27` ; `apps/console/server/lib/mcp-tokens.ts` |
| S6 — autorisations | `crates/server-core/src/authz.rs:19–74,91–160` ; `crates/server-core/src/scope.rs` ; `crates/server-api/src/auth.rs` |
| S7 — JWT et requête API | `crates/server-auth/src/verifier.rs:37–45,145–198,207–247` ; `crates/server-auth/src/jwks.rs` ; `crates/server-api/src/auth.rs:239–285` |
| S8 — relais | `crates/server-api/src/routes/terminal.rs:191–225` ; `crates/server-api/src/routes/desktop.rs` ; `crates/server-api/src/routes/files.rs` ; `crates/server-relay/src/config.rs:19–109` ; `crates/server-relay/src/lib.rs:378–390` |
| S9 — extension IA | `crates/server-api/src/mcp/mod.rs:61–93` ; `crates/server-api/src/mcp/tools.rs` ; `crates/server-api/src/mcp/desktop.rs` ; `crates/server-api/src/routes/ai_actions.rs:74–87,244–254` ; `crates/server-core/src/repo/ai_actions.rs` ; `docs/adr/0022-actions-des-agents-ia.md` |
| S10 — données et traces | `crates/server-core/migrations/0004_ip_audit.up.sql` ; `crates/server-core/src/repo/terminal_recordings.rs:319–346` ; `crates/server-relay/src/recording.rs` ; `crates/server-tasks/src/scheduler.rs:199–216,657–661` ; `crates/server/src/lib.rs:274–275` |
