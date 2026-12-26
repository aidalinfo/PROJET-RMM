# Cible de sécurité — PALMI (PROJET-RMM)

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-ST-001 |
| Révision / date | 0.2 — 24 décembre 2026 |
| État | Projet éditeur, non approuvé, non déposable en l'état ; réserves listées au §6 |
| Base de description | Version déclarée 0.17.20, commit `6a971e719d633ace5fe35376e70370327f5880c9` (`main` au 24 décembre 2026). Le document 06 porte sur 0.17.20 ; les documents 03, 04, 07, 08, 13 et 16 restent rédigés sur 0.9.0, commit `1bdb78c` (RES-16) |
| Commanditaire proposé | Pulse myIT ; personne morale, adresse et signataire à confirmer |
| Concepteur déclaré dans le dépôt | Aidalinfo / Pulse myIT (`NOTICE`) ; identité juridique à confirmer |
| Pilotes proposés | Responsable produit et responsable sécurité, à nommer |
| Validation | Revue technique éditeur signée, puis CESTI et Centre de certification national selon le processus applicable |
| Suivi | [DOS-02 / #63](https://github.com/pulsemyit/Palmi/issues/63) ; périmètre [DOS-01 / #62](https://github.com/pulsemyit/Palmi/issues/62) |

| Révision | Objet |
| --- | --- |
| 0.1 | Rédaction initiale sur le code 0.9.0, commit `1bdb78c` |
| 0.2 | Description refaite sur la version 0.17.14, puis portée sur la 0.17.20. Catégories exclusives par composant, inventaire des interfaces (routes hors OpenAPI, IPC, CLI, options), spécification exacte des mécanismes à la place des garanties non démontrées, menaces reliées aux interfaces, réserves explicites. Complétée le 24 décembre 2026 par les réponses de l'humain à DS-04, DS-05 et DS-06 (§6.2) |

Cette cible décrit le produit observé et un profil candidat. Elle ne présente aucune exigence proposée comme déjà implémentée et ne constitue pas une cible acceptée par l'ANSSI. Sa structure suit les exigences E_CSPN_ST_1 à E_CSPN_ST_23 de NOTE-09 v1.0 telles que résumées dans le [référentiel](01-referentiel-et-livrables.md) ; le contrôle exigence par exigence et ses réserves figurent dans la [matrice](09-matrice-exigences-preuves.md), §2.

### Conventions de lecture

- **Catégories exclusives.** Chaque élément du système appartient à une seule catégorie : **P** (produit évalué), **E** (environnement de confiance, couvert par une hypothèse H-xx) ou **A** (attaquant potentiel, acteur A-xx). Un élément absent de la configuration évaluée est marqué **hors configuration** ; ses interfaces encore présentes dans un artefact livré restent décrites au §4 et au §5.
- **Classement provisoire.** Lorsque le classement dépend d'une décision ouverte, la catégorie retenue est la plus prudente et le point est noté DS-xx (§6.2). Une décision contraire modifiera la cible.
- **Deux séries de décisions.** Les DS-xx sont propres à cette cible. Les D-xx désignent les décisions du [document de périmètre](16-perimetre-et-applicabilite.md), §6 (#62).
- **Choix par délégation.** Les choix DS-01 à DS-03 portent la mention « réponse de l'agent local, pas un accord humain ». Ils orientent la rédaction ; ils ne valent ni décision de l'humain, ni décision écrite de l'éditeur, ni avis du CESTI ou du CCN (§6.2).
- **Réponses de l'humain.** DS-04, DS-05 et DS-06 reposent sur des réponses de l'humain transmises le 24 décembre 2026 (§6.2). Elles fixent le profil **visé**. `RMM_PROFILE=cspn`, le profil d'authentification privilégiée et la coupure de la mise à jour automatique **n'existent pas dans le code** : tout ce qui en dépend est écrit comme attendu.
- **Mécanismes.** Le §3 décrit ce que fait le code à la base de description, puis ce qui n'est **pas** revendiqué. Les sources sont données sous la forme `chemin:ligne`.
- **Preuves.** Les tests positifs et de refus de chaque fonction, et les résultats d'exécution disponibles, sont dans la [matrice](09-matrice-exigences-preuves.md), §5. L'existence d'un test ne vaut pas résultat sur un artefact candidat.

## 1. Produit à évaluer

### 1.1 Désignation, version et livraison

PALMI est une plateforme d'administration de parcs à distance, publiée sous AGPL-3.0-only (`Cargo.toml:8`, `LICENSE`). Le `README.md`, le `NOTICE` et la console emploient ce nom ; « PROJET-RMM » était le nom de code, et l'agent Windows et l'application Android s'annoncent « Pulse RMM » (`crates/agent-windows-host/src/versioninfo.rs`). La désignation commerciale du produit évalué reste à arrêter par l'éditeur (D-04 du document 16).

La version 0.17.20 (`Cargo.toml:6`, `apps/console/package.json:3`) est une référence de lecture. Elle n'est pas désignée comme version à certifier : la version candidate, ses artefacts et leurs empreintes seront figés dans le [manifeste](13-manifeste-evaluation.json) (#75, #83).

| Composant | Contenu à la base de description | Version ou référence observée | Configuration candidate | Preuve à compléter |
| --- | --- | --- | --- | --- |
| Console | `apps/console` : Nuxt 4, Nitro, Better Auth | 0.17.20 ; `better-auth` et `@better-auth/oauth-provider` 1.7.28 ; image d'exécution `gcr.io/distroless/nodejs24-debian13` épinglée par digest (`build/console/Dockerfile:60`) | Image Linux amd64, authentification locale | Digest de l'image finale ; liste des points d'accès Better Auth effectifs (RES-05) |
| Serveur | `crates/server` et `server-*` assemblés dans `rmm-server` : API, gateway, relais, planificateur | 0.17.20 ; Rust 1.99.1 (`rust-toolchain.toml:4`) ; image `gcr.io/distroless/cc-debian13` épinglée (`build/server/Dockerfile:79`) ; aucune fonctionnalité Cargo optionnelle dans les crates serveur | Image Linux amd64, une instance | Digest et dépendances compilées |
| Agent Windows | `crates/agent`, `agent-windows`, `agent-windows-host` ; service, assistant de bureau, icône de notification, service de reprise | 0.17.20 ; construit par `build/agent-windows/Dockerfile` | Windows x86_64, service `SYSTEM` | SHA-256 du binaire remis et vérification de sa signature Authenticode (ADR 0032), que l'agent ne contrôle pas lui-même (§3, FS-07) ; preuve que la mise à jour automatique est coupée, une fois la coupure développée (DS-06, RES-17) |
| Proxy | Image `rmm-caddy` construite par l'éditeur : Caddy et module `caddy-l4` | Caddy 2.11.9, `caddy-l4` v0.1.3 (`deploy/compose/caddy/Dockerfile:15-16,31`) ; Go obtenu au build (`GOTOOLCHAIN=auto`, ligne 23) | `Caddyfile` livré | Digest, version de Go effective, fichier effectif |
| Configuration livrée | `deploy/compose` (Compose, Caddyfile, `.env.example`, génération des secrets), migrations `crates/server-core/migrations` et schéma `auth` | Fichiers du commit | Pile Compose de référence | Empreintes et valeurs effectives expurgées |
| Outils d'exploitation | CLI `rmm-server` et `console-admin`, scripts `deploy/backup` | Fichiers du commit | Livrés avec la pile | Empreintes ; recette par un tiers (#79) |
| Base de données | Image tierce `postgres:17.12-trixie` épinglée par digest (`deploy/compose/docker-compose.yml:51`) | 17.12 | Instance dédiée à la pile, dans le produit (DS-02) | Digest, configuration effective, suivi des correctifs du moteur (#74, #80) |
| Agents Linux, macOS, Android | `crates/agent-linux`, `agent-macos`, `agent-android`, `android/` | 0.17.20 | **Hors configuration** (DS-04, réponse de l'humain : seul l'agent Windows x86_64 est admis dans le profil) | Absence des binaires dans le paquet ; routes serveur associées traitées au §5 |
| Extension MCP/IA | Routeur `/mcp` Rust, fournisseur OAuth de la console, demandes d'actions IA | 0.17.20 | **Hors configuration** (D-01, option A) ; coupé par défaut, routes OAuth en 404 (§5) | Preuve d'exclusion sur la livraison (RES-07, #65) |

**Règle de périmètre.** Le document 16 (§6) retient par délégation l'option A : console, serveur, Caddy, PostgreSQL et agent Windows x86_64, en auto-hébergement seul. Ce choix porte la mention « réponse de l'agent local, pas un accord humain » ; il n'est ni une décision écrite de l'éditeur, ni un avis du CESTI ou du CCN. Il n'autorise pas à omettre une interface encore accessible dans un artefact livré : le serveur et la console servent aussi les pages Android, les téléchargements publics, les formulaires du site public et les routes d'onboarding. L'humain a confirmé l'exclusion des agents autres que Windows x86_64 et des fonctions de l'offre hébergée (DS-04) ; leur fermeture reste à développer. Ces interfaces sont décrites au §4 et traitées au §5.

### 1.2 Concepteurs, domaines et dépendances

| Point | État à la base de description | Source |
| --- | --- | --- |
| Concepteur et titulaire des droits | Aidalinfo / Pulse myIT ; personne morale exacte à confirmer (#81) | `NOTICE`, `LICENSE` |
| Code repris de tiers | Aucun emprunt de code déclaré ; MeshCentral et RustDesk sont étudiés comme références, sans code transposé | `NOTICE`, `CLAUDE.md` |
| Ressources tierces distribuées | Polices Geist et Geist Mono (SIL OFL 1.1) | `NOTICE` |
| Dépendances Rust | 446 paquets résolus dans `Cargo.lock` (toutes cibles confondues) ; aucune section `[patch]` | `Cargo.lock`, `Cargo.toml` |
| Dépendances TypeScript | Verrouillées dans `pnpm-lock.yaml` ; aucune dépendance corrigée localement déclarée | `pnpm-lock.yaml`, `pnpm-workspace.yaml` |
| Composants intégrés aux images | Images de base épinglées par digest ; Caddy recompilé avec `caddy-l4` | Dockerfiles de `build/` et `deploy/compose/caddy` |
| Dépendances cryptographiques principales | `rustls` 0.23.46 avec fournisseur `ring` 0.17.14, `ed25519-dalek` 3.0.0, `sha2`, `scrypt`, `getrandom` ; Better Auth 1.7.28 | [dossier cryptographique](04-mecanismes-cryptographiques.md), §2 |

Le nombre de paquets d'un verrou ne vaut pas inventaire d'un binaire : la SBOM par artefact, l'état de maintenance, les versions plus récentes et les correctifs disponibles à la date du gel restent à produire (#74, RES-10). Aucune absence de vulnérabilité n'est déduite des versions lues.

**Domaines.** Les domaines techniques envisagés sont le logiciel applicatif client-serveur, les applications web et la cryptographie. Les domaines d'agrément exacts du laboratoire sont confirmés par le CESTI et le CCN (#62, #81). La note relative au contrôle d'accès physique (NOTE-07) n'est pas appliquée au seul motif que le produit possède un RBAC.

### 1.3 Usage attendu

Des opérateurs authentifiés administrent des équipements appartenant à des organisations distinctes : inventaire, bureau distant, terminal, scripts, transfert de fichiers, déploiement de paquets et correctifs, lecture des journaux Windows. Le service de l'agent s'exécute en `SYSTEM` ; le contrôle des autorisations au niveau serveur est donc déterminant.

Le produit vise notamment un prestataire administrant plusieurs clients. Une compromission d'un compte d'organisation ou d'un agent ne doit pas permettre d'atteindre les ressources d'une autre organisation. Un administrateur d'instance ou de l'hôte dispose de pouvoirs plus larges, décrits ci-dessous.

Le serveur et le relais traitent les échanges en clair après terminaison de leurs canaux TLS. **Aucun chiffrement de bout en bout protégeant les données contre le serveur RMM n'est revendiqué.**

### 1.4 Configuration et catégories exclusives

Le profil proposé est une installation auto-hébergée sur un hôte Linux dédié, avec la pile Compose livrée, un navigateur opérateur et des agents Windows x86_64. L'édition et le build de Windows, la distribution et le noyau de l'hôte, Docker et les navigateurs restent à figer (#71). Le [guide d'installation](06-installation-securisee.md) décrit l'installation serveur de ce profil ; l'installation de l'agent Windows y reste à compléter.

| Élément du système | Catégorie | Référence | Justification |
| --- | --- | --- | --- |
| Console Nitro / Better Auth (code et image `rmm-console`) | P | FS-01, FS-02, FS-09, FS-12 | Code et image de l'éditeur |
| `rmm-server` : API, gateway, relais, planificateur | P | FS-02 à FS-08, FS-11 | Code et image de l'éditeur |
| Agent Windows et ses processus auxiliaires | P | FS-04 à FS-07, FS-09 | Binaires de l'éditeur, exécutés en `SYSTEM` |
| Configuration livrée : Compose, Caddyfile, migrations, schémas et rôles SQL créés par le produit | P | FS-03, FS-09 | Fournie par l'éditeur ; les trois rôles de connexion SQL (ADR 0031) en font partie |
| CLI `rmm-server` et `console-admin`, scripts de sauvegarde | P | FS-09, FS-10 | Fournis par l'éditeur |
| Caddy et `caddy-l4`, compilés dans l'image `rmm-caddy` | P (DS-01, par délégation) | FS-09, FS-11 | Image construite et livrée par l'éditeur : composant tiers intégré, non maîtrisé par l'utilisateur |
| PostgreSQL (image officielle non modifiée, épinglée par digest) | P (DS-02, par délégation) | FS-03, FS-08, FS-09 | Composant tiers livré par la pile Compose ; il porte le cloisonnement des rôles, les données et les journaux |
| Hôte Linux, moteur de conteneurs, réseau interne Compose | E | H-01, H-11 | Administrés par l'exploitant ; le lien JWKS en HTTP interne en dépend |
| Collecteur de métriques interne | E | H-01 | Rattaché au réseau interne ; aucune route publique |
| Système Windows du poste : noyau, SCM, DPAPI, sessions WTS | E | H-02 | Maintenu par l'exploitant client |
| Administrateurs locaux et comptes `SYSTEM` du poste | E | H-02 | Ils peuvent lire la clé d'identité de l'agent (FS-04) |
| Utilisateur local sans privilège d'un poste | A | A-04 | Doit être tenu hors des interfaces locales de l'agent |
| Poste distant compromis, agent compromis, données qu'il émet | A | A-05 | Le serveur et les autres organisations doivent être préservés |
| Navigateur et poste d'administration | E | H-03 | Poste dédié ou maîtrisé, distinct d'un poste piloté par une IA |
| Internet, réseaux clients et équipements de transit | A | A-01 | Interception, altération, rejeu, saturation |
| Relais SMTP choisi par l'exploitant | E | H-04 | Délivre les liens d'invitation et de réinitialisation |
| Clients OAuth, services et agents IA | A | A-06 | Une réponse d'IA ne décide jamais d'un droit |
| Membres viewer et technician d'une organisation | A | A-02 | Attaquants au-delà de leurs capacités et de leur organisation |
| Owner et admin d'organisation | A | A-03 | Légitimes dans leur mandat ; attaquants pour toute autre organisation et pour les droits d'instance |
| Administrateur d'instance (rôle global `admin`) et administrateur de l'hôte | E | H-01, H-08 | De confiance pour la configuration et le stockage ; l'usurpation d'identité reste tracée (FS-08) |
| Auditeur des traces | A | A-10 | Lecture bornée par la capacité `ViewAudit` |
| Chaîne de construction et de publication de l'éditeur | E | H-05 | Sources revues, artefacts identifiés, chaîne relevée sur la 0.17.20 ([10](10-configuration-et-livraison.md) § 2) ; réglages de la plateforme de construction à prouver (10 § 9, #75) |
| Fournisseurs de dépendances et d'images de base | A | A-09 | Risque de chaîne d'approvisionnement, réduit par les verrous et digests |
| Stripe, Feedback Hub, formulaires du site (Brevo), onboarding et signature Openapi, registres d'entreprises, inscription libre (exclusion non confirmée) | Hors configuration | §5 | Coupés par défaut ; plusieurs routes restent montées et répondent 404 ou 503 (§5, DS-04, RES-07, RES-15) |
| Agents Linux, macOS, Android ; agent Windows aarch64 | Hors configuration | §5, DS-04 | Refus attendu dans le profil, non développé : la passerelle les admet encore, et les interfaces serveur associées sont présentes |

### 1.5 Dépendances et maintenance

Les composants Rust sont verrouillés dans `Cargo.lock`, les composants TypeScript dans `pnpm-lock.yaml`, les images de base par digest. Les outils téléchargés pendant la construction sont figés par empreinte ; les paquets système du constructeur ne le sont pas (10 § 2.2). Les bibliothèques à code natif, notamment `ring` et les codecs vidéo, font partie de l'inventaire.

La [gestion de configuration](10-configuration-et-livraison.md) définit comment figer les dépendances réellement compilées et leurs options. Un audit planifié des dépendances et une analyse Trivy bloquante sur les vulnérabilités `CRITICAL` des images existent (`.seve/workflows/`, `docs/exploitation/release.md`). La politique de maintenance (#80) et l'inventaire par binaire (#74) restent à produire.

## 2. Problème de sécurité

### 2.1 Biens sensibles

| ID | Bien | Propriétés recherchées | Localisation |
| --- | --- | --- | --- |
| B-01 | Droits d'administration des parcs | Authenticité, intégrité, disponibilité | Sessions, JWT, capacités, tâches et agents |
| B-02 | Secrets d'authentification et clés | Confidentialité, intégrité, disponibilité contrôlée | Better Auth, clés d'identité agent/serveur, clé TLS du plan agent, sauvegardes |
| B-03 | Données des organisations | Confidentialité, intégrité, séparation | Base, fichiers, sorties de commandes, écrans, inventaire, enregistrements de terminal |
| B-04 | Instructions et logiciels exécutés | Authenticité, intégrité, fraîcheur | API, files de tâches, dépôt de paquets, mises à jour, agent |
| B-05 | Traces d'administration | Attribution, intégrité, disponibilité | `rmm.audit_log`, `rmm.instance_audit_log`, enregistrements, exports |
| B-06 | Disponibilité du service RMM et des postes | Disponibilité, bornage des ressources | Gateway, relais, décodeurs, planificateur, agents |
| B-07 | Version et configuration du produit | Authenticité, intégrité, identifiabilité | Images, binaires, migrations, manifeste et guides |
| B-08 | Identités et politiques d'organisation | Intégrité, séparation, révocation | Membres, machines, groupes, listes d'IP, accès IA, fonctionnalités |

### 2.2 Utilisateurs et autres acteurs

| ID | Acteur | Catégorie | Pouvoirs et attentes |
| --- | --- | --- | --- |
| A-01 | Tiers réseau non authentifié | A | Atteint les interfaces publiées I-01 à I-03 |
| A-02 | Membre viewer ou technician d'une organisation | A | Capacités de son rôle (`crates/server-core/src/authz.rs`) dans son organisation active seulement |
| A-03 | Owner ou admin d'organisation | A | Légitime dans son organisation ; aucune confiance inter-organisations ni d'instance |
| A-04 | Utilisateur local standard d'un poste administré | A | Atteint les interfaces locales I-14 à I-18 |
| A-05 | Agent ou poste compromis d'une organisation | A | Possède une identité d'agent valide de son organisation |
| A-06 | Client OAuth, système automatisé ou agent IA | A | Agit pour un utilisateur dans la limite de son consentement et des capacités de cet utilisateur |
| A-07 | Administrateur d'instance et de l'infrastructure | E | Configuration, base, volumes, sauvegardes, CLI |
| A-08 | Équipe de livraison et opérateurs des clés | E | Publication des images et binaires, clés de sauvegarde et de signature macOS |
| A-09 | Fournisseurs de dépendances et d'images | A | Peuvent introduire un composant altéré |
| A-10 | Auditeur des traces | A | Lecture des traces de son organisation ; ne doit pas obtenir de secret |

L'éditeur n'a aucun accès d'administration distant permanent dans le profil auto-hébergé. Les interfaces qu'il opère pour la livraison (registre d'images, publication des agents, mises à jour) sont décrites en I-22 et traitées par H-05 et T-05.

### 2.3 Mesures environnementales

| ID | Type | Mesure exigée dans le profil proposé | Responsable |
| --- | --- | --- | --- |
| H-01 | IT/organisation | Hôte et moteur de conteneurs maintenus ; accès privilégiés nominatifs ; ports internes 3000, 5432, 8080, 8443, 9464 non publiés | Exploitant |
| H-02 | IT | OS des postes supporté et corrigé ; administrateurs locaux de confiance | Exploitant client |
| H-03 | IT/personnel | Poste d'administration dédié ou maîtrisé, navigateur maintenu ; pas d'approbation depuis un poste piloté par une IA | Organisation |
| H-04 | IT | Canal SMTP de confiance ; messageries des administrateurs protégées | Exploitant |
| H-05 | Organisation | Sources revues ; artefacts remis identifiés ; clés de livraison gérées séparément ; serveur de mise à jour administré par des personnes de confiance | Éditeur et exploitant |
| H-06 | Physique | Accès physique aux serveurs et sauvegardes limité aux personnes autorisées | Exploitant |
| H-07 | IT | Horloge fiable et surveillée (JWT de 300 s, tolérance de 10 s) | Exploitant |
| H-08 | Organisation | Revue des habilitations ; départs traités ; comptes d'urgence séparés ; administrateurs d'instance nominatifs | Responsable sécurité |
| H-09 | IT | Sauvegardes chiffrées ; clés privées de déchiffrement et clé publique de vérification conservées hors de l'hôte ; restauration testée | Exploitant |
| H-10 | Organisation | Application des correctifs de sécurité publiés pour la version et le périmètre | Éditeur et exploitant |
| H-11 | IT | Réseau interne Compose réservé aux conteneurs de la pile ; PostgreSQL non publié ; accès superutilisateur réservé à l'administrateur de l'hôte | Exploitant |
| H-12 | Organisation | Agent installé et mis à niveau par un administrateur autorisé, à partir du paquet remis, après vérification de sa signature d'éditeur et de son SHA-256 ; aucune version d'agent publiée ni campagne lancée sur l'instance évaluée | Exploitant |

Une mesure d'environnement n'élimine pas un attaquant représentatif : les techniciens de toutes les organisations ne sont pas supposés honnêtes, et l'utilisateur local d'un poste reste un attaquant.

### 2.4 Menaces

Les interfaces I-xx sont définies au §4.

| ID | Menace | Acteurs | Biens | Interfaces | Fonctions | Hypothèses |
| --- | --- | --- | --- | --- | --- | --- |
| T-01 | Usurpation de compte ou de session opérateur | A-01, A-02, A-06 | B-01, B-02 | I-01, I-04, I-05 | FS-01, FS-02, FS-09 | H-03, H-04, H-07, H-08 |
| T-02 | Franchissement d'organisation ou de rôle | A-02, A-03, A-05, A-10 | B-03, B-08 | I-01, I-04, I-06 | FS-02, FS-03 | H-01 |
| T-03 | Usurpation d'agent ou de serveur, rejeu | A-01, A-05 | B-01, B-04 | I-02, I-06 | FS-04, FS-05 | H-02, H-05, H-09, H-12 |
| T-04 | Action ou session poursuivie après retrait d'un droit | A-02, A-03, A-06 | B-01, B-04 | I-01, I-04, I-05, I-06 | FS-02, FS-06 | H-07, H-08 |
| T-05 | Substitution de version ou de paquet, retour à un état vulnérable | A-01, A-09 | B-04, B-07 | I-06, I-20, I-22 | FS-07, FS-10 | H-05, H-09, H-10, H-12 |
| T-06 | Élévation locale par l'agent ou ses auxiliaires | A-04 | B-01, B-02, B-03 | I-14 à I-18 | FS-06, FS-09 | H-02 |
| T-07 | Altération, perte ou attribution erronée d'une trace | A-02, A-03, A-05 | B-05 | I-04, I-05, I-08 | FS-08 | H-01, H-07, H-08 |
| T-08 | Saturation, messages disproportionnés, erreurs de décodage | A-01, A-05 | B-06 | I-01, I-02, I-04, I-06 | FS-11 | H-01 |
| T-09 | Contournement du consentement ou des bornes d'une action IA | A-06 | B-01, B-03, B-04 | I-01, I-04, I-05 | FS-06, FS-12 (conditionnelle) | H-03 |
| T-10 | Fuite de secrets par la configuration, les journaux ou une sauvegarde | A-01, A-04, A-09 | B-02, B-07 | I-12, I-13, I-17, I-20 | FS-09, FS-10 | H-01, H-02, H-06, H-09 |
| T-11 | Mise en service d'une configuration non conforme ou d'une interface censée être coupée | A-01, A-06 (erreur d'exploitation comprise) | B-01, B-07 | I-01, I-03, I-04, I-07 | FS-09 et guides | H-01, H-05, H-08, H-10 |

Le [registre de menaces](05-menaces-et-risques.md) précise scénarios, mesures existantes, lacunes et priorités. Il ne constitue pas un atelier EBIOS Risk Manager.

## 3. Fonctions de sécurité

Chaque fonction est décrite par son comportement à la base de description, puis par ce qui **n'est pas revendiqué**. Une fonction ne sera revendiquée dans la cible finale que si ses preuves (matrice §5) sont produites sur les artefacts candidats.

### FS-01 — Authentification des opérateurs

- **Comportement.** Better Auth 1.7.28 : mot de passe d'au moins 12 caractères et adresse vérifiée exigée (`apps/console/server/lib/auth.ts:984-985`), `/sign-up/email` seulement avec une invitation en attente et la clé de son lien (`:662-672`) ; l'inscription libre a ses propres routes, fermées par défaut et refusées au démarrage hors mode hébergé (`apps/console/server/lib/signup/config.ts:79-88`), limitation de débit en mémoire (`:74`). TOTP et codes de secours disponibles (`:1139`). Sur une session ouverte, un code TOTP vérifié met à jour `stepUpAt`, repris par `auth_time` (`:293-296`) ; au cinquième code faux la session est supprimée (`:935-956`). Une session d'usurpation par un administrateur n'obtient ni jeton d'API ni accès OAuth (`:349`). Un owner ou un admin peut exiger d'un membre l'activation du TOTP ou un nouveau mot de passe (ADR 0038) : tant que l'exigence n'est pas remplie, les routes de la console sont refusées en 403 et le jeton d'API ne porte ni organisation ni rôle (`apps/console/server/lib/account-guard.ts`).
- **Non revendiqué.** La MFA n'est imposée à **aucun** rôle : chaque utilisateur l'active lui-même, sauf exigence posée compte par compte. Les échecs sont bornés par la limitation de débit et, à la vérification du second facteur pendant la connexion, par le verrouillage de Better Auth (10 échecs, 15 minutes ; `docs/securite/releves/211226-d.md`). La fraîcheur `auth_time` de 15 minutes exigée pour approuver une action IA (`crates/server-api/src/routes/ai_actions.rs:262`) et pour les actions sensibles sur les membres (`apps/console/server/lib/member-admin.ts`) prouve une session récente, **pas** la présentation d'un second facteur. Profil visé : DS-05, non développé (#68).

### FS-02 — Autorisations

- **Comportement.** Chaque requête `/api/v1` suit la chaîne de `crates/server-api/src/auth.rs:374-435` : IP client (en-tête `X-Forwarded-For` lu seulement derrière un proxy déclaré), JWT EdDSA vérifié avec `verify_strict` contre le JWKS (émetteur, audience, expiration ; `alg: none` refusé), organisation active, `OrgScope`, liste d'IP de l'organisation, fonctionnalités de l'organisation, capacité `Need<…>` de la matrice à quatre rôles (`crates/server-core/src/authz.rs`). Les refus de capacité et d'IP sont audités. Côté console, seul un owner nomme, modifie ou retire un owner (`apps/console/server/lib/auth.ts:739-773`) et une requête ne vise que l'organisation active (`:674-690`). Un owner ou un admin peut désactiver l'appartenance d'un membre : ses sessions ouvertes sur cette organisation sont supprimées et ses nouveaux jetons n'y portent plus de rôle ; les actions qui touchent le compte entier sont refusées si la personne appartient aussi à une autre organisation (`apps/console/server/lib/member-admin.ts`). Une session de terminal, de bureau ou de fichiers ouverte par un navigateur porte une autorisation à échéance : elle expire avec le jeton présenté, plus 10 s ; pour la prolonger, le navigateur présente un jeton neuf, qui repasse la même chaîne (`crates/server-relay/src/authority.rs`, `crates/server-api/src/viewer_lease.rs`).
- **Non revendiqué.** La révocation n'est **pas immédiate**. Le rôle est figé dans un JWT de 300 s, plus 10 s de tolérance : après un retrait ou une rétrogradation, une requête ou une session de relais déjà ouverte peut continuer jusqu'à cette échéance, soit 310 s au plus selon le code. Ce délai n'est ni mesuré sur un artefact, ni approuvé comme borne de la cible. Après un retrait, les nouveaux jetons ne portent plus de rôle dans cette organisation. Autre limite connue, détail en accès restreint. Écarts ouverts sur les routes de la console : #290, #292, #307, #312. Borne de révocation : #67, RES-08.

### FS-03 — Séparation des organisations

- **Comportement.** `OrgScope` n'a que trois constructeurs et des champs privés ; des doctests `compile_fail` empêchent d'en fabriquer un ou de lire une ressource sans lui (`crates/server-core/src/scope.rs:4-24,211-265`). Le test C3 couvre 32 tables et un méta-test impose que toute table portant `organization_id` y figure (`crates/server-core/tests/c3_etancheite.rs:64-112`) ; le test HTTP vérifie un 404 inter-organisations sur chaque route OpenAPI à identifiant (`crates/server-api/tests/c3_http.rs:113`) ; la console a son propre test, dont deux méta-tests imposent que chaque point d'accès Better Auth et chaque route de `server/api` soient éprouvés ou déclarés sans ressource d'organisation (`apps/console/tests/integration/c3-console.spec.ts:682-705`). Au transfert d'une machine, les commandes, cibles de déploiement et cibles de campagne en cours de l'ancienne organisation sont closes `cancelled` dans la même transaction (`crates/server-core/src/repo/machines.rs:454-457`).
- **Non revendiqué.** Des cas manquent encore au test C3 (#152, #295). Les tables d'instance (`agent_releases`, `instance_audit_log`) sont hors cloisonnement par construction et réservées à l'administrateur d'instance. Un jeton MCP peut porter plusieurs organisations d'une même personne (FS-12, #293).

### FS-04 — Canal et identité agent/serveur

- **Comportement.** TLS 1.3 uniquement (`crates/agent/src/tls.rs:98`), fournisseur `ring`, schéma `wss://` seul. L'agent épingle le SHA-256 du **certificat feuille DER complet** et ignore chaîne, nom et dates ; la signature TLS 1.3 de possession de la clé du certificat reste vérifiée (`tls.rs:48-85`). Le serveur n'exige **aucun certificat client** (`tls.rs:101` ; `crates/server-gateway/src/identity.rs:164-165`). L'authentification mutuelle est applicative : nonces de 32 octets tirés par `getrandom` des deux côtés, transcription SHA-256 (`rmm-handshake-v1`, version, empreinte du certificat, deux nonces, clé publique de l'agent), signatures Ed25519 séparées par rôle (`agent\0`, `server\0`) et vérifiées par `verify_strict` (`crates/protocol/src/handshake.rs:208-270`). La clé publique du serveur est retenue au premier enrôlement puis toute autre clé est refusée (`crates/agent/src/handshake.rs:149-155`).
- **Non revendiqué.** Ce n'est **pas un mTLS X.509**. La transcription couvre l'empreinte du certificat et les nonces frais de chaque connexion ; aucune propriété n'est revendiquée au-delà. Autre limite connue, détail en accès restreint. La clé d'identité Windows est une graine chiffrée par DPAPI dans la portée de l'utilisateur `SYSTEM` (`crates/agent-windows/src/keystore.rs:280-288`) dans un répertoire réservé à `SYSTEM` et aux administrateurs (`crates/agent-windows/src/sddl.rs:19`) : elle est **exportable par tout processus `SYSTEM` ou administrateur** ; aucun TPM ni clé matérielle non exportable. Aucune rotation de l'identité agent, de l'identité serveur ni de l'épingle n'est implémentée (#70, RES-09).

### FS-05 — Enrôlement

- **Comportement.** Jeton `rmm_enr_` de 32 octets aléatoires, seul son SHA-256 est conservé ; durée de 1 s à 30 jours, 1 à 10 000 usages ; consommation par un `UPDATE` conditionnel dans la transaction qui crée la machine et écrit l'audit ; révocation par `revoked_at` ; refus d'un jeton connu audité, une fois par jeton mort présenté en boucle (`crates/server-core/src/repo/enrollment.rs:28-31,104-152,230,291-395`). L'agent efface le jeton de sa configuration après enrôlement.
- **Non revendiqué.** L'acheminement initial de l'URL, de l'épingle et du jeton par le paquet d'installation est une hypothèse (H-05, H-12). Les copies du jeton dans des fichiers d'installation ou des journaux restent à vérifier (TEST-43).

### FS-06 — Sessions et opérations distantes contrôlées

- **Comportement.** Les commandes de l'agent forment une énumération fermée ; un type inconnu reçoit une erreur (`crates/protocol/src/messages.rs:24-83`, `crates/agent/src/dispatch.rs:207-331`). Aucun moteur de script n'est embarqué ; `RunCommand` transmet un script PowerShell, cmd, sh ou bash exécuté sous `SYSTEM` ou l'utilisateur connecté, ce qui est la fonction attendue. Le relais impose un jeton de jambe à usage unique de 60 s comparé en temps constant (`crates/server-relay/src/token.rs:13-65`), des quotas (256 sessions, 32 par organisation, 8 spectateurs) et l'échéance d'autorisation décrite en FS-02. Annuler un déploiement demande à l'agent d'arrêter l'installation de paquet en cours, s'il annonce cette capacité ; un correctif Windows va au bout (`crates/server-api/src/routes/deployments.rs`, ADR 0039). Couper le bureau, le terminal ou les fichiers d'une organisation ferme ses sessions ouvertes (`crates/server-api/src/routes/features.rs:55-91`). Les paramètres d'un script passent par l'environnement de l'interpréteur, jamais en argument, et la valeur d'un paramètre secret n'est pas conservée (ADR 0029). Consentement au bureau distant par groupe : `Ask` (dialogue de 20 s, seul « Oui » ouvre), `Notify`, `None` ; défaut `prompt` = `Ask` (`crates/agent-windows/src/desktop/consent.rs:35,128-200`, `crates/server-core/migrations/0001_parc.up.sql:11`). Les tubes nommés de l'assistant de bureau n'acceptent que `SYSTEM`, refusent les clients distants et vérifient le PID de l'assistant lancé (`crates/agent-windows/src/desktop/native/service.rs:61,266-300`).
- **Non revendiqué.** Le consentement est appliqué par l'agent, pas par le serveur ; sans utilisateur connecté la session s'ouvre (`crates/agent-windows/src/desktop/consent.rs:84-86`) et le mode `None` n'affiche rien. Le contrôle du PID et la DACL des tubes ne sont couverts par aucun test automatisé. Le dépannage visuel par un agent IA relève de FS-12.

### FS-07 — Authenticité et mise à niveau de l'agent

- **Profil visé (DS-03, par délégation ; à réaliser).** Le paquet d'agent est signé par l'éditeur avant le gel, installé de façon contrôlée après vérification de cette signature (H-12), et la mise à jour automatique est désactivée par deux barrières (DS-06, réponse de l'humain) : un réglage de l'agent, qui n'annonce plus la capacité et refuse l'ordre du serveur ; le serveur, qui retire les routes de mise à jour. **Ni l'une ni l'autre n'est codée.** Aucune de ces propriétés n'est revendiquée avant sa preuve sur l'artefact candidat.
- **Écart avec le code.** Aucun réglage ne coupe aujourd'hui la mise à jour automatique : le service Windows l'active toujours (`crates/agent-windows-host/src/app.rs:56,199-208`), la configuration de l'agent n'a pas de clé pour elle et le serveur monte toujours les routes de publication, de campagne et de téléchargement. Sans version publiée par l'administrateur d'instance, aucune campagne n'a de binaire à servir ; c'est une mesure d'exploitation (H-12), pas une désactivation (RES-17). Le protocole prévoit déjà un agent sans cette capacité : il ne l'annonce pas, le serveur l'écarte des campagnes et un ordre reçu malgré tout est refusé (`crates/agent/src/dispatch.rs:319-329`, `crates/server-core/src/repo/agent_updates.rs:583-591`) ; seule la version Google Play de l'agent Android l'utilise.
- **Comportement observé de la mise à jour automatique, hors du profil visé.** Agents Windows, Linux et macOS : identifiant de version contrôlé, version différente de la version courante, taille de 1 octet à 512 Mio, téléchargement sur le TLS épinglé sans redirection, taille exacte et SHA-256 fournis par le serveur (`crates/agent/src/update/mod.rs:177-191,283,289`, `update/fetch.rs:134-141`). Le candidat est essayé sous probation et doit écrire un marqueur après sa poignée de main ; sinon l'ancien binaire est remis (délai de 30 à 3 600 s, 3 démarrages au plus ; service de reprise Windows `rmm-agent-recovery`) (`update/mod.rs:63-70,343-375,446-547`). Android : même nom de paquet, mêmes signataires, `versionCode` strictement supérieur, confirmation par l'utilisateur (`android/src/fr/pulsemyit/rmm/Updater.java:103-120`).
- **Non revendiqué.** Depuis la 0.17.25, postérieure à la base de description, les agents Windows, Linux et macOS vérifient avant le téléchargement une signature Ed25519 détachée, liée à la version, au système, à l'architecture, à la taille et au SHA-256 du binaire, avec les clés publiques compilées dans l'agent (`crates/agent/src/update/signature.rs`, [ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)) ; cette cible ne la revendique pas encore. Aucune protection contre le retour à une version antérieure sur les agents de bureau (choix d'ADR 0007 pour la reprise). À la livraison, `rmm-agent.exe` est signé en Authenticode par Azure Artifact Signing et horodaté ; au tag `v*`, une construction non signée échoue (ADR 0032). Cette signature sert à l'exploitant et à Windows au premier lancement ; elle n'est contrôlée ni par la passerelle, ni par l'agent lors d'une mise à jour. Le binaire Linux ne porte pas d'autre signature que la signature détachée ; la signature interne de macOS n'est pas vérifiée par l'agent non plus. La vérification de la signature à l'installation est faite par l'administrateur ou par Windows, hors du produit : elle relève de H-12 et non d'une fonction de sécurité du produit.

### FS-08 — Traçabilité

- **Comportement.** Deux journaux, par organisation et d'instance (`crates/server-core/src/audit.rs:3-5`) : horodatage, type et identifiant d'acteur, action, cible, issue (succès, échec, refus), IP source, détails. Les mutations Rust via `WriteTx` écrivent l'audit dans leur transaction (`crates/server-core/src/db.rs:275-296`). Un déclencheur refuse tout `UPDATE` du journal (`crates/server-core/migrations/0004_ip_audit.up.sql:34-43`, `0009_audit_instance.up.sql:22-24`). La console journalise connexions, second facteur, mots de passe, organisations, invitations, rôles et actions d'administration, y compris les refus, selon la table `apps/console/server/lib/audit.ts:68-154`. Pour les actions servies par Better Auth (`/api/auth/*`) pendant une usurpation, l'acteur inscrit est l'administrateur réel et la personne représentée figure en détail (`apps/console/server/lib/auth.ts:823-834`) ; l'affirmation porte sur ces seules actions. Un test impose que chaque chemin modifiant de Better Auth soit audité ou déclaré sans audit avec sa raison. Une action d'administration d'instance réussie mais non auditée rend une erreur `AUDIT_WRITE_FAILED` (`:868-873`). La purge de rétention (365 jours par défaut) est lancée par le planificateur ou par `rmm-server purge-retention`, et chaque passage qui supprime est inscrit au journal d'instance (`crates/server-tasks/src/conservation.rs`).
- **Non revendiqué.** **Aucune non-répudiation**, ni preuve contre un administrateur de l'hôte ou de la base (#77). Les rôles SQL de `rmm-server` et de la console pour les tables du parc sont membres du propriétaire de ces tables, qui peut retirer le déclencheur d'ajout seul (ADR 0031) : l'intégrité du journal n'est pas revendiquée face à un processus serveur compromis. Autre limite connue, détail en accès restreint. Les refus et lectures sensibles sont écrits hors transaction, au mieux ; côté console, l'action a déjà eu lieu quand l'écriture d'audit échoue, et hors administration d'instance l'échec n'est que journalisé. Déconnexion et changement d'organisation active ne sont pas audités. Export indépendant : #77.

### FS-09 — Configuration, filtrage d'accès et secrets

- **Comportement.** La console refuse de démarrer sans `BETTER_AUTH_URL`, `DATABASE_URL` ou avec un `BETTER_AUTH_SECRET` de moins de 32 caractères, un mode d'exploitation (`RMM_HOSTING_MODE`) ou d'inscription (`RMM_SIGNUP_MODE`) inconnu, une configuration Stripe partielle en mode hébergé, une configuration de signature partielle, une plage CIDR ou des origines de redirection MCP invalides (`apps/console/server/lib/config.ts:86-179,287-298`, `ip-filter.ts:251-255`). Filtrage IP en deux couches : Caddy (`@denied`, `deploy/compose/caddy/Caddyfile:87-98`) puis application, par instance et par organisation, `X-Forwarded-For` lu seulement depuis le proxy de confiance (`crates/server-core/src/ip.rs`) ; sur l'écouteur agents, un en-tête PROXY v2 est exigé de ce proxy et porte l'adresse de l'agent (ADR 0030). Le réseau Compose est en double pile, IPv6 compris. En-têtes de sécurité sur toutes les réponses de la console et de l'API : HSTS, `X-Frame-Options: DENY`, `nosniff`, `Referrer-Policy` et une CSP limitée à `frame-ancestors`, `object-src` et `base-uri` (`deploy/compose/caddy/Caddyfile:52-59`, `apps/console/nuxt.config.ts:14-20`). Trois rôles de connexion SQL : `rmm` (comptes, schéma `auth`), `rmm_console_data` et `rmm_server` (schéma `rmm`) ; `rmm-server` n'a aucun droit sur `auth` (`deploy/compose/postgres/roles.sql`). Secrets générés par `deploy/compose/generate-secrets.sh` ; mot de passe refusé en argument de la CLI. Clés d'identité protégées par droits de fichiers (0600/0700) ou DPAPI et ACL (FS-04).
- **Contrôle de l'installation.** `install.sh check --profil cspn`, postérieur au tag v0.17.20, compare la configuration écrite et les conteneurs en marche aux règles N1 à N16 du [guide d'installation](06-installation-securisee.md), §8. Il **signale** les écarts et rend un code d'erreur ; il ne modifie rien, n'empêche pas le démarrage et n'active aucun profil : il ne remplace pas `RMM_PROFILE=cspn`, non développé (DS-04). Il ne voit ni l'hôte, ni le réseau, ni l'agent.
- **Non revendiqué.** Une liste d'IP vide vaut absence de restriction. Une URL de console en `http://` n'arrête pas la console : l'authentification répond en erreur. Ces configurations sont refusées par le contrôle ci-dessus, pas par le produit au démarrage. La CSP ne borne pas l'origine des scripts (pas de `script-src`) (RES-11). Le rôle `rmm` de la console reste propriétaire de la base (#194), et des écarts restent ouverts sur la pose des rôles (#300). Les secrets Better Auth et la clé privée JWKS sont en base, chiffrés par le secret de l'application selon l'ADR 0002, sans rotation configurée (#69).

### FS-10 — Sauvegarde et restauration

- **Comportement.** Chiffrement `age` vers des destinataires publics (clé privée refusée dans le fichier de destinataires) ; manifeste des SHA-256, de l'empreinte du certificat et de la clé d'identité ; signature `ssh-keygen -Y` d'espace `rmm-sauvegarde`, vérifiée avec une clé publique conservée hors de la sauvegarde ; à la restauration, signature, manifeste, empreintes et déchiffrement complet sont contrôlés avant démarrage, puis l'empreinte du certificat servi est comparée. Une restauration complète refuse une sauvegarde de plus de 30 jours (`--age-max`), et une date signée qui ne correspond pas au nom du répertoire. Avec `--sans-signature`, elle s'arrête après l'affichage des images et exige leur empreinte pour continuer (`deploy/backup/lib.sh`, `deploy/backup/restaurer.sh:17-27,147-170`).
- **Non revendiqué.** Rien ne prouve qu'une sauvegarde est la **dernière** : une sauvegarde signée de moins de 30 jours peut ramener un droit retiré depuis. L'opérateur peut relever `--age-max` ou restaurer sans signature après confirmation. Un répertoire renommé ne donne qu'un avertissement. Écart ouvert : #301.

### FS-11 — Résistance aux entrées hostiles

- **Comportement.** Trames de contrôle bornées à 4 Mio et de relais à 8 Mio, refusées avant analyse ; version de protocole vérifiée (`crates/protocol/src/lib.rs:45-57`, `codec.rs`). Écouteur agents : 1 024 connexions non admises au plus, 5 s par étape et 15 s en tout avant authentification, 64 Kio lus au plus d'un pair anonyme, 32 admissions simultanées, 512 connexions de téléchargement (`crates/server-gateway/src/config.rs:38-50`, `limits.rs:61`, `gateway.rs:91`). Après authentification, l'inventaire, l'audit d'origine agent, le débit et les trames illisibles d'une session sont bornés (`crates/server-gateway/src/limits.rs`). Files de diffusion du relais bornées en octets. Écouteur opérateur : lecture des en-têtes en 30 s, requête en 60 s (`crates/server/src/operator.rs:49-50`). Corps des requêtes de la console bornés avant Better Auth (`apps/console/server/lib/body-limit.ts`).
- **Non revendiqué.** Aucune disponibilité sous charge illimitée. Le délai de poignée de main et la limite de taille des messages WebSocket côté agent ne sont pas testés. Les bornes d'un agent sont propres à une session et repartent à la reconnexion (#284) ; écarts ouverts sur les enregistrements et les verrous du relais (#283, #286). Mesure sous charge : #73.

### FS-12 — Accès automatisé conditionnel (MCP et actions IA)

- **Comportement.** Si l'extension est retenue : client OAuth agissant pour un utilisateur, JWT d'accès de 300 s d'audience `<base>/mcp`, jeton de rafraîchissement de 14 jours, portée `rmm:actions` distincte, accès IA désactivé par défaut pour chaque organisation et vérifié à chaque appel d'outil, 120 appels par minute et par utilisateur.
- **Lien au client OAuth (#66).** Le jeton doit nommer son client : `azp` et `client_id` absents, vides ou divergents donnent un refus **401** (`crates/server-auth/src/mcp.rs:144-159`, `crates/server-api/src/mcp/mod.rs:185-201`). Une demande d'action est rattachée à l'organisation, à la personne et au client qui l'a proposée. Un autre client de la même personne ne peut ni la lire, ni la lister, ni l'annuler, ni piloter la session de bureau qu'elle ouvre : il reçoit « introuvable », et le refus est audité (`crates/server-core/src/repo/ai_actions.rs:671-690,884-930`, `crates/server-api/src/mcp/tools.rs:968-1028`, `mcp/desktop.rs`).
- **Décision humaine.** Une personne valide chaque demande dans la console, avec une session de moins de 15 minutes. Pendant un dépannage visuel, les écritures de la console de cette personne sont refusées et ses autres sessions de relais coupées ; si l'état est illisible, la console refuse aussi (`apps/console/server/lib/auth.ts:500-517`, `apps/console/server/middleware/01.ai-session-guard.ts`). Réinitialisation de mot de passe, bannissement et révocation de sessions suppriment les jetons OAuth ; un changement de mot de passe ne le fait que si la personne ferme aussi ses autres sessions (`apps/console/server/lib/auth.ts:330-341`).
- **Non revendiqué.** La fonction n'est **pas revendiquée** : l'IA est hors du profil retenu par délégation (D-01, option A), et son éligibilité relève du CCN (#62). Un jeton donne accès à toutes les organisations de la personne où l'IA est activée (#293). Le JWT d'accès survit jusqu'à 310 s à la révocation. La validation ne prouve pas un second facteur ; le profil visé l'exige (DS-05, non développé, #68).

### Formulations retirées ou remplacées

| Formulation à ne plus employer | Spécification exacte | Source |
| --- | --- | --- |
| « mTLS », « authentification TLS mutuelle » | TLS 1.3 sans certificat client, épinglage du certificat serveur, authentification mutuelle applicative Ed25519 | FS-04 |
| « Chiffrement de bout en bout » (CDC S3) | Chiffrement de transport par segment ; le serveur et le relais voient les données | §1.3, FS-04 |
| « Clé non exportable », « ne quitte jamais le poste » (CDC S4) | Clé générée localement, jamais transmise par le protocole, exportable par `SYSTEM` ou un administrateur | FS-04 |
| « Vérification d'empreinte et de signature » des mises à jour (CDC S6) | SHA-256 et taille fournis par le serveur sur TLS épinglé ; depuis la 0.17.25, signature Ed25519 détachée vérifiée par l'agent ([ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)) ; signature Authenticode posée à la livraison Windows, non vérifiée par l'agent ; mise à jour automatique à couper dans le profil visé (DS-06, à développer) | FS-07 |
| « Journal non répudiable » (CDC S8) | Traçabilité attribuée, protégée contre `UPDATE`, sans preuve contre un administrateur de base | FS-08 |
| « Authentification forte », « MFA » sans qualification | TOTP disponible, imposé à aucun rôle ; fraîcheur de connexion de 15 minutes pour les actions IA | FS-01 |
| « Révocation immédiate des droits » | JWT et sessions de relais ouvertes valables jusqu'à 310 s après le retrait, selon le code ; délai non mesuré | FS-02 |
| « MCP désactivé » | Sans `RMM_MCP_RESOURCE` : `/mcp` absent, serveur d'autorisation OAuth et découverte en 404 ; le code reste présent dans les images | §5 |

L'alignement des textes publics (CDC, README, guides) sur ces formulations est suivi par #76.

### Argumentaire de couverture à valider

| Menace | Justification des fonctions et conditions |
| --- | --- |
| T-01 | FS-01 établit l'identité, FS-02 borne les droits et FS-09 restreint les chemins d'accès d'A-01/A-02. H-03, H-04, H-07 et H-08 couvrent poste, récupération, temps et comptes. Tant que la MFA n'est pas imposée aux rôles privilégiés, un mot de passe compromis suffit : couverture partielle. Le profil retenu pour DS-05 l'impose à tous les comptes, mais il n'est pas développé. |
| T-02 | FS-02 vérifie la capacité et FS-03 rattache chaque ressource à l'organisation d'A-02, A-03, A-05 ou A-10. Le transfert clôt les ordres en cours ; la preuve sur artefact et les cas manquants de C3 restent à produire (#295). |
| T-03 | FS-04 lie la connexion au certificat épinglé et aux identités Ed25519, FS-05 contrôle l'entrée d'un agent. H-05, H-09 et H-12 couvrent installation, fourniture de l'épingle et reprise. Sans rotation, une compromission de clé impose une réinstallation (#70). |
| T-04 | FS-02 applique le retrait aux nouveaux jetons et fait expirer les sessions de relais ; FS-06 ferme les sessions d'une fonctionnalité coupée. La borne de 310 s reste à approuver et à mesurer : couverture partielle (#67). |
| T-05 | Dans le profil visé, l'authenticité de l'agent repose sur la signature d'éditeur vérifiée à l'installation (H-12) et sur la coupure de la mise à jour automatique, dans l'agent et sur le serveur (DS-06), qui reste à développer (RES-17). En l'état, FS-07 ne garantit que l'intégrité **par rapport au serveur**. FS-10 couvre l'intégrité des sauvegardes ; H-05 la chaîne de publication. Couverture partielle. |
| T-06 | FS-06 et FS-09 tiennent A-04 hors des tubes, répertoires et processus réservés à `SYSTEM`. H-02 suppose un noyau maintenu, pas l'honnêteté des utilisateurs locaux. Chaque OS retenu se teste séparément. |
| T-07 | FS-08 attribue et date les actions et refuse leur modification. H-01, H-07 et H-08 rendent l'administrateur de base de confiance ; sans export indépendant, aucune preuve contre lui n'est revendiquée (#77). |
| T-08 | FS-11 borne les étapes accessibles à A-01 et A-05 avant et après authentification. H-01 apporte la capacité de l'hôte ; aucune disponibilité sous charge illimitée. |
| T-09 | FS-06 et FS-12 imposent une décision humaine et un arrêt ; H-03 sépare le poste d'approbation. Fonction conditionnelle ; hors configuration, la menace porte sur la fermeture effective (§5, RES-07). |
| T-10 | FS-09 limite exposition et droits, FS-10 protège les sauvegardes. H-01, H-02, H-06 et H-09 n'excluent ni A-04 ni A-09. |
| T-11 | FS-09 refuse au démarrage plusieurs configurations invalides ; `install.sh check --profil cspn` signale les autres écarts du guide 06, sans empêcher le démarrage ; le test des options exclues (TEST-26, TEST-27) et une installation par un tiers doivent prouver le reste. |

## 4. Surface d'attaque et interfaces

### 4.1 Écouteurs, canaux et outils

| ID | Interface | Exposition | Authentification et contrôle | Source |
| --- | --- | --- | --- | --- |
| I-01 | TCP 443, SNI console (Caddy, TLS terminé) | Publique, filtrée par `RMM_PROXY_ALLOWED_IPS` sauf exemptions | Voir §4.2 et §4.3 | `deploy/compose/caddy/Caddyfile:47-169` |
| I-02 | TCP 443, SNI agents, passage TCP `layer4` vers 8443 | Publique | TLS terminé par `rmm-server` (FS-04) ; en-tête PROXY v2 ajouté par Caddy | `Caddyfile:25-41` |
| I-03 | TCP 80 | Publique (`docker-compose.yml:345`) | Aucun site explicite ; comportement implicite de Caddy (redirection, ACME) à constater (RES-12) | `Caddyfile` |
| I-04 | HTTP 8080, écouteur opérateur de `rmm-server` | Interne | `/healthz`, `/readyz` ; `/api/v1/*` (JWT) ; `POST /mcp` si `RMM_MCP_RESOURCE` ; retrait de `/api/v1` par `RMM_CONSOLE_API_DISABLED` | `crates/server/src/lib.rs:109-113,271-273`, `probes.rs:63-64` |
| I-05 | HTTP 3000, Nitro | Interne, joint par Caddy | §4.2 | `apps/console/server/` |
| I-06 | TLS 8443, écouteur agents | Interne, joint par I-02 | En-tête PROXY v2 exigé du proxy ; `/agent` (poignée de main), `/relay` (jeton de jambe), `/packages/{deployment}/{machine}/{token}`, `/packages/agent/{campaign}/{machine}/{token}` ; tout autre chemin : 404 | `crates/server-gateway/src/gateway.rs:71-98,420-456`, `crates/server-tasks/src/download.rs:84-86` |
| I-07 | HTTP 9464, `/metrics` | Désactivé dans le binaire ; activé par le Compose sur l'adresse interne | Aucune authentification ; aucune route Caddy | `crates/server/src/config.rs:384-393`, `telemetry.rs:47` |
| I-08 | PostgreSQL 5432 | Interne au produit (DS-02), sans TLS, non publié | Mot de passe de chacun des trois rôles (FS-09) ; superutilisateur pour le service `db-roles` et l'administrateur de l'hôte | `deploy/compose/docker-compose.yml:51` |
| I-09 | SMTP sortant | Sortant | Hôte, port, TLS et authentification fixés par l'exploitant | `apps/console/server/lib/mailer.ts` |
| I-10 | Récupération du JWKS par `rmm-server` | Interne, HTTP `http://console:3000/api/auth/jwks` | Aucune ; intégrité par H-11 | `crates/server-auth/src/jwks.rs:50-88` |
| I-11 | Sortant facultatif : Stripe, Brevo, Openapi eSignature, registres d'entreprises, script Feedback Hub chargé par le navigateur | Hors configuration | §5 | `apps/console/server/lib/billing.ts`, `lead.ts`, `onboarding/`, `app/plugins/feedback.client.ts` |
| I-12 | CLI `rmm-server` : `serve`, `cert-fingerprint`, `transfer-machine`, `record-backup`, `purge-retention` | Hôte, exploitant | Accès à l'hôte et à la base | `crates/server/src/main.rs:39-53`, `admin.rs` |
| I-13 | CLI `console-admin` : `bootstrap`, `admin create`, `org …` (création, membres, fin de contrat), `group create`, `enrollment …`, `ip-allowlist …`, `retention run` | Hôte, profil Compose `admin` | Accès direct à PostgreSQL ; mot de passe refusé en argument | `apps/console/server/lib/cli/main.ts:274-470`, `docker-compose.yml:195-205` |
| I-14 | Tubes nommés de l'assistant de bureau Windows `\\.\pipe\rmm-desktop-<id>-i/-c` | Local | DACL `SYSTEM` seul, instance unique, clients distants refusés, PID vérifié | `crates/agent-windows/src/desktop/pipe.rs:13-32`, `native/service.rs:61,266-300` |
| I-15 | Assistant de notification (tray) sous le jeton utilisateur, tubes anonymes | Local, session utilisateur | Seule requête acceptée : fin de session | `crates/agent-windows-host/src/tray.rs:1-58`, `crates/desktop/src/tray/mod.rs:99-102` |
| I-16 | Dialogue de consentement `WTSSendMessageW` | Local, session utilisateur | Émis par le service, sans processus tiers | `crates/agent-windows/src/desktop/consent.rs:26-27` |
| I-17 | Fichiers : `C:\ProgramData\rmm` (état, `agent.key.dpapi`), `C:\Program Files\rmm`, scripts dans `C:\ProgramData\rmm\jobs` | Local | ACL `SYSTEM` et Administrateurs, points d'analyse refusés ; scripts lisibles par le SID de l'utilisateur cible | `crates/agent-windows/src/sddl.rs:19,72-128`, `exec/native.rs:827-834` |
| I-18 | Processus lancés en session utilisateur (ConPTY, exécution `LoggedOnUser`) et service de reprise | Local | Jeton obtenu par `WTSQueryUserToken` ; objet de tâche pour l'assistant | `crates/agent-windows/src/conpty/native.rs:144-220`, `crates/agent-windows-host/src/recovery.rs` |
| I-19 | Port d'écoute réseau de l'agent | **Aucun** dans le code de production | Sans objet | Seuls des tests ouvrent un `TcpListener` |
| I-20 | Sauvegardes importées : `sauvegarder.sh`, `verifier.sh`, `restaurer.sh` | Hôte, exploitant | FS-10 | `deploy/backup/` |
| I-21 | Paquets et versions d'agent importés par les opérateurs | API I-04 | Capacités `ManagePackages`, administrateur d'instance pour `agent-releases` | `crates/server-api/src/routes/packages.rs`, `agent_updates.rs` |
| I-22 | Interfaces de livraison de l'éditeur : registre d'images, publication des agents (`tools/release/publish-agents.mjs`) | Éditeur et exploitant | Jeton d'administrateur d'instance ; `publish-agents.mjs` refuse un exécutable Windows non signé et une version retirée ; droits de publication à prouver (10 § 9, #75) | `tools/release/` |

### 4.2 Routes de la console (Nitro), hors contrat OpenAPI

| Route | Authentification | Remarque | Source (`apps/console/`) |
| --- | --- | --- | --- |
| `ALL /api/auth/*` | Selon le point d'accès Better Auth | Organisations, administration, second facteur, `/token`, `/jwks`, fournisseur OAuth ; Stripe seulement en mode hébergé | `server/api/auth/[...all].ts`, `server/lib/auth.ts:1118-1216` |
| `/api/auth/oauth2/{authorize,token,register,consent,continue,userinfo,revoke,introspect,public-client,public-client-prelogin}` | Points d'accès OAuth ; enregistrement dynamique **sans authentification** quand le MCP est servi ; autres `/oauth2/*` et `/admin/oauth2/*` en 404 | **404 pour tous sans `RMM_MCP_RESOURCE`** | `server/lib/mcp-oauth.ts:75-92`, `server/lib/auth.ts:1091,1178-1188` |
| `GET /.well-known/oauth-protected-resource[/mcp]`, `/.well-known/oauth-authorization-server[/…]`, `/.well-known/openid-configuration[/…]` | Publique | **404 `MCP_DISABLED` sans `RMM_MCP_RESOURCE`** | `server/routes/.well-known/`, `server/lib/mcp-handlers.ts:62-90` |
| `GET /api/console/mcp-consent` | Session et requête signée HMAC | — | `server/lib/mcp-handlers.ts:120-154` |
| `GET /api/console/mcp-clients`, `DELETE /api/console/mcp-clients/:clientId` | Session ; clients de l'appelant seulement ; suppression auditée | — | `server/lib/mcp-handlers.ts:161-205` |
| `GET /api/console/members` | Session et organisation active, appartenance relue | — | `server/lib/console-handlers.ts:21-34` |
| `POST /api/console/members/:memberId/actions` | Owner ou admin de l'organisation active, jamais sur soi-même ; moins de 15 minutes depuis la connexion ou un code TOTP pour les actions sensibles ; audité, refus compris | Désactiver, réactiver, exiger ou réinitialiser le TOTP, exiger un nouveau mot de passe, envoyer un lien, déconnecter (ADR 0038) | `server/lib/member-admin.ts` |
| `GET /api/console/invitations/:id` | **Publique** (lien porteur de capacité) | — | `server/lib/console-handlers.ts:42-50` |
| `GET /api/console/instance` | Session et rôle d'instance `admin` | — | `server/lib/instance-info.ts:137-149` |
| `/api/auth/subscription/*`, `/api/auth/billing/overview`, `POST /api/auth/stripe/webhook` | Owner ; webhook vérifié par signature Stripe | Absentes hors mode hébergé (`RMM_HOSTING_MODE`), même si les variables Stripe sont posées | `server/lib/billing.ts`, `server/lib/auth.ts:455-458` |
| `/api/console/onboarding/**`, `/api/console/onboarding-reviews/**` | Session vérifiée hors usurpation ; administrateur d'instance pour les revues | Coupé par défaut : la liste dit pourquoi, le reste répond 404 | `server/lib/onboarding/handlers.ts` |
| `POST /api/public/lead`, `/api/public/altcha-challenge` | **Publiques**, exemptées de la liste d'IP ; origine, preuve de travail, débit, taille bornés | 503 sans `BREVO_API_KEY` | `server/lib/lead.ts`, `server/lib/altcha.ts` |
| `GET, POST /api/public/signup`, `GET /api/public/signup/challenge`, `POST /api/public/signup/complete` | **Publiques**, soumises à la liste d'IP ; origine, preuve de travail à la demande, débit et plafonds | **404 sans `RMM_SIGNUP_MODE=self-service`**, qui exige le mode hébergé | `server/lib/signup/handlers.ts` |
| `GET, POST /api/console/signup` | Session, hors usurpation | Création de l'organisation après inscription ; même condition | `server/lib/signup/handlers.ts` |
| `POST /api/public/esign/openapi` | **Publique**, soumise à la liste d'IP ; secret d'en-tête, plages facultatives | 404 quand l'onboarding est coupé | `server/lib/onboarding/handlers.ts:280-318` |
| Intergiciel `00.ip-filter` | Toutes les routes | Exemptions : webhook Stripe, formulaires du site, image des courriels, ressources statiques, page Android ; OAuth et découverte MCP seulement si le MCP est servi | `server/middleware/00.ip-filter.ts:46-73`, `server/lib/download-page-exemptions.ts:21-41` |
| Intergiciel `01.ai-session-guard` | Écritures de `/api/console/**` | 409 pendant un dépannage visuel IA de la personne | `server/middleware/01.ai-session-guard.ts` |
| Intergiciel `02.account-guard` | Toutes les routes `/api/console/**` avec session | 403 si le compte a une exigence en attente ou si l'appartenance est désactivée | `server/middleware/02.account-guard.ts` |

Le méta-test `c3-console.spec.ts:682-705` fige dans le dépôt la liste des points d'accès de Better Auth 1.7.28 et de ses greffons, et échoue si l'un n'est pas classé. Leur liste effective reste à extraire de l'artefact candidat (RES-05).

### 4.3 API opérateur `/api/v1` et routes hors OpenAPI

Les 114 opérations `/api/v1` sont déclarées dans le contrat OpenAPI produit par le même routeur que le code (`crates/server-api/src/lib.rs:85-256`) et engagé dans `packages/api-client/openapi.json`, y compris les visionneuses WebSocket et SSE. Ce contrat est la liste de référence ; la matrice rôle × capacité de chaque route est testée (`crates/server-api/tests/roles.rs`).

| Route `/api/v1` sans compte (`security(())`) | Contrôle | Source |
| --- | --- | --- |
| `GET /agent-downloads/{token}` | Jeton de téléchargement porteur, 10 téléchargements par défaut, révocable | `crates/server-api/src/routes/agent_updates.rs:416-419` |
| `GET /download-pages/{slug}`, `POST /download-pages/{slug}/link` | Page Android activée par l'organisation ; mot de passe vérifié par scrypt | `crates/server-api/src/routes/download_pages.rs:141-182` |

| Route hors OpenAPI | Écouteur | Contrôle | Source |
| --- | --- | --- | --- |
| `/healthz`, `/readyz` | I-04 | Aucun ; non routées par Caddy (repli vers la console) | `crates/server/src/probes.rs:63-64` |
| `POST /mcp` | I-04 | `RMM_MCP_ALLOWED_CIDRS`, JWT MCP d'audience dédiée ; liste d'IP d'organisation non appliquée, sauf depuis la 0.17.25 aux outils `desktop_*` hors `desktop_session_end` (`crates/server-api/src/mcp/desktop.rs`, `require_allowed_ip`) | `crates/server-api/src/mcp/mod.rs:143,177-207`, `crates/server-api/src/mcp/desktop.rs` |
| `/metrics` | I-07 | Aucun | `crates/server/src/telemetry.rs:47` |
| `/agent`, `/relay`, `/packages/...` | I-06 | FS-04, jeton de jambe, jeton de téléchargement | `crates/server-gateway/src/gateway.rs:71-73` |

## 5. Options, fonctions désactivées et variantes

| Option ou variante | Défaut | Mécanisme quand elle est coupée | Preuve de refus existante | Écart |
| --- | --- | --- | --- | --- |
| Routeur `/mcp` (`RMM_MCP_RESOURCE`) | Non posée | Route absente du serveur (`crates/server/src/config.rs:177`) | Aucune identifiée | Test d'absence à ajouter (TEST-26) |
| Fournisseur OAuth et découverte MCP | Coupés (même variable) | 404 sur `/oauth2/*`, `/admin/oauth2/*` et `/.well-known/*` ; aucune exemption de liste d'IP (`apps/console/server/lib/auth.ts:1087-1091`) | `apps/console/tests/integration/console-securite.spec.ts` : inscription anonyme, autorisation, jeton et découverte en 404 | Code et tables présents dans l'image ; preuve sur artefact (RES-07, #65) |
| Accès IA par organisation | Désactivé (aucune ligne) | Refus à l'exécution à chaque appel d'outil | `crates/server-api/tests/mcp.rs` : `un_outil_lit_le_parc_de_l_organisation_et_respecte_le_reglage_et_le_role` | Inclus dans #65 |
| Fonctionnalités d'organisation : bureau, terminal, scripts, fichiers, paquets, journaux | Activées | 403 `feature_disabled`, routes montées ; couper bureau, terminal ou fichiers ferme leurs sessions ; les routes d'arrêt restent ouvertes | `crates/server-api/tests/fonctionnalites.rs` : `une_fonctionnalite_coupee_est_refusee_a_tous_les_roles_et_rallumable`, `couper_le_terminal_ferme_les_sessions_ouvertes_de_l_organisation`, `couper_une_fonctionnalite_laisse_arreter_ce_qui_tourne`, `le_serveur_mcp_applique_les_interrupteurs` | Fermeture testée pour le terminal ; passages planifiés déjà en file (#311) |
| Facturation Stripe et mode hébergé (`RMM_HOSTING_MODE`) | `self-hosted` | Routes en 404, webhook compris, même si les variables Stripe sont posées ; relevé des appareils facturables arrêté et `GET /billing/usage` en 404 ; exemption de liste d'IP du webhook statique | `tests/integration/billing.spec.ts` (aucune route) ; `crates/server-api/tests/usage_facturable.rs` : `en_auto_hebergement_la_route_n_existe_pas` | Exemption à retirer ou justifier (#65) |
| Formulaires du site (Brevo, ALTCHA) | Sans `BREVO_API_KEY` | 503 sans appel sortant ; exemption statique | `tests/unit/lead.spec.ts` : sans configuration, 503 sans appel | Exclus du profil (DS-04) ; routes encore montées et publiques, à retirer (RES-07, RES-15) |
| Onboarding, signature Openapi, registres d'entreprises | Drapeau `RMM_ESIGN_OPENAPI_ENABLED` absent, et non transmis par le Compose livré | Aucun prestataire construit ; 404 sauf la liste | `tests/integration/onboarding.spec.ts` : aucune requête vers Openapi | Exclus du profil (DS-04) ; retrait des routes à développer (RES-07, RES-15) |
| Inscription libre (`RMM_SIGNUP_MODE`) | `invitation` | Routes en 404 sans courriel ; `self-service` refusé au démarrage hors mode hébergé | `tests/integration/signup.spec.ts` : toutes les routes en 404 ; `tests/unit/signup.spec.ts` : refusée hors mode hébergé | Apparue après la carte sur l'offre hébergée : exclusion proposée, **non confirmée** (RES-15) ; déjà signalée hors profil par le contrôle du guide 06 (N10), ce qui ne vaut pas confirmation ; routes montées |
| Feedback Hub | Sans configuration | Script non chargé | `tests/unit/feedback.spec.ts` | Script sans SRI si activé (#53) |
| Pages publiques Android | Désactivées par organisation | API en 404 à l'exécution ; la page `/d/…` s'affiche sans donnée (200, guide 06 §7.2) ; exemptions Caddy et Nitro statiques | `crates/server-api/tests/pages_telechargement.rs` | Exclues du profil (DS-04) ; routes et exemptions à retirer (RES-07) |
| Lien public de téléchargement d'agent | Jeton | Route publique permanente ; lien borné en durée et en nombre, révocable (migration `0026`) | `crates/server-api/tests/installeurs.rs` | — |
| Métriques | Coupées dans le binaire, activées par le Compose ; coupées par le modèle du profil (`deploy/compose/.env.cspn.example`) | Écouteur non ouvert | — | Si l'exploitant les active : réseau interne, sans authentification |
| API opérateur (`RMM_CONSOLE_API_DISABLED`) | Activée | Route `/api/v1` retirée | — | Sans objet pour le profil |
| Enregistrement des terminaux | Activé | Paramètre d'organisation | `crates/server-api/tests/terminal_recordings.rs` | Données sensibles, secrets saisis compris ; plafond incomplet (#283) |
| Consentement `None` | Possible par groupe | Session sans dialogue | `consent.rs:les_trois_modes_du_groupe` | Profil : interdire ou justifier |
| Restauration `--sans-signature` | Option explicite | Arrêt, puis empreinte des images exigée | `deploy/backup/tests/run.sh` | Provenance non prouvée après confirmation (RES-13) |
| Mise à jour automatique de l'agent | **Active**, sans réglage pour la couper | Aucun ; profil visé : coupée dans l'agent et routes retirées du serveur (DS-03, DS-06) | Pour un agent qui n'annonce pas la capacité : `crates/server-core/tests/db_mises_a_jour.rs` : `un_agent_sans_auto_mise_a_jour_est_ecarte_de_la_campagne` | Réglage de l'agent, retrait des routes et preuves à produire (DS-06, RES-17) |
| Vérification de signature des mises à jour par l'agent | Exigée depuis la 0.17.25, sans réglage pour la couper ([ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)) | Mise à jour refusée sans signature valable | `crates/agent/tests/update.rs` | Sans objet si la mise à jour automatique est coupée ; sinon revendication à décider |
| Graine de démonstration | Refusée en production | `NODE_ENV=production` | `server/scripts/seed.ts:85-89` | Vérifier l'image |
| Agents Linux, macOS, Android | Construits par leurs Dockerfiles | Absents du paquet évalué | — | Refus à la connexion attendu dans le profil (DS-04), non développé : le serveur accepte toujours ces familles d'OS |

**Profil d'instance attendu, non développé.** `RMM_PROFILE=cspn` doit fermer les variantes exclues sans modifier le produit hors de ce profil. **Le poser aujourd'hui n'a aucun effet.** L'inventaire, le comportement attendu et les essais sont tenus par le document 17 de [#65](https://github.com/pulsemyit/Palmi/issues/65), à relier ici dès son intégration. Le système d'un agent est déclaré par l'agent : le refus attendu borne la configuration, il n'arrête pas un agent qui mentirait.

Une désactivation n'est retenue qu'avec la preuve qu'aucune interface de la fonction n'est atteignable ; une désactivation incomplète est corrigée et testée avant l'acceptation du profil.

## 6. Réserves et décisions ouvertes

### 6.1 Réserves

| ID | Réserve | Effet sur la cible | Suivi |
| --- | --- | --- | --- |
| RES-01 | Le texte de NOTE-09 v1.0 n'a pas pu être relu le 4 décembre 2026 (accès automatisé refusé par le site) ; la correspondance E_CSPN_ST repose sur la lecture du 4 décembre consignée dans 01 | Confronter chaque exigence au texte archivé avec son empreinte | #62 |
| RES-02 | Périmètre et catégories choisis par délégation seulement (document 16, §6 ; DS-01, DS-02) ; ni décision écrite de l'éditeur, ni avis du CESTI ou du CCN | Les catégories P de Caddy et de PostgreSQL peuvent changer (Q-04) | #62 |
| RES-03 | Version, artefacts et empreintes non figés | Aucune propriété n'est attachée à un binaire | #75, #83 |
| RES-04 | Aucun résultat d'essai sur artefact candidat ; seuls des résultats d'exécution des tests du dépôt sont référencés | Fonctions « à démontrer » | #78 |
| RES-05 | Points d'accès Better Auth figés par un méta-test du dépôt, non extraits de l'artefact | §4.2 à confirmer pour `/api/auth/*` | #63, #65 |
| RES-06 | Comportements Windows natifs (DPAPI réel, DACL et PID des tubes, consentement WTS) testés sous Linux avec des substituts ou non testés | FS-04, FS-06 et FS-09 à éprouver sur Windows | #78, #82 |
| RES-07 | Options exclues coupées par défaut, mais leur code reste dans les images ; pages Android, webhook Stripe et formulaires du site gardent des routes montées et des exemptions statiques ; le profil `RMM_PROFILE=cspn` retenu pour les fermer (DS-04) n'est pas développé ; rien n'est constaté sur l'artefact | Exclusion non démontrée | #65 |
| RES-08 | Délai de révocation de 310 s déduit du code, ni mesuré ni approuvé ; autre limite connue, détail en accès restreint | T-04 couverte partiellement | #67 |
| RES-09 | Aucune rotation des identités agent/serveur ni de l'épingle | Compromission = réinstallation du parc | #70 |
| RES-10 | SBOM par artefact et état de maintenance des dépendances absents, moteur PostgreSQL et Caddy compris | E_CSPN_ST_11 incomplète | #74, #80 |
| RES-11 | CSP sans restriction de l'origine des scripts | T-01 couverte partiellement | #71, #53 |
| RES-12 | Comportement du port 80 non constaté sur la configuration livrée | Interface I-03 à décrire | #71 |
| RES-13 | Fraîcheur d'une sauvegarde bornée à 30 jours, réglable ; restauration non signée possible après confirmation | FS-10 limitée | #79, #301 |
| RES-14 | Revue technique signée de la cible non réalisée | Révision non approuvée | #63 |
| RES-15 | Formulaires du site public, onboarding, signature Openapi et registres d'entreprises : exclus du profil par l'humain (DS-04), mais absents de l'inventaire du document 16. Inscription libre (ADR 0035), intégrée le 23 décembre 2026, après la carte : exclusion **non confirmée** | Classement tranché sauf pour l'inscription libre ; inventaire à compléter, fermeture à développer et à prouver | #62, #65 |
| RES-16 | Documents 03, 04, 07, 08, 13 et 16 rédigés sur 0.9.0 ; 02, 05, 06 et 09 sur 0.17.20 | Écarts possibles entre pièces du dossier | #63, #64, #71, #72 |
| RES-17 | Mise à jour automatique de l'agent non désactivable dans le code : les deux barrières retenues (DS-06) restent à développer ; vérification de signature à l'installation non éprouvée sur l'artefact | Les choix DS-03 et DS-06 ne sont pas réalisés ; T-05 couverte partiellement | #63, #65, #75 |

### 6.2 Choix par délégation et réponses de l'humain

Les documents de travail antérieurs nommaient ces points D-01 à D-05 ; ils sont renommés DS-xx pour ne pas se confondre avec ceux du [document 16](16-perimetre-et-applicabilite.md).

**Choix par délégation, non confirmés par l'humain.** Origine : réponses aux cartes Sève de #63, transmises par le pilote Sève le 21 décembre 2026, données par l'agent local du poste sur délégation de l'humain (« Pour RMM prends les décisions pour moi, tu fais au mieux, l'objectif est de simplifier la certification. »). L'app les marque « réponse de l'agent local, pas un accord humain ». Une décision écrite de l'éditeur reste à obtenir.

| ID | Question | Choix par délégation | Conséquence | Reste à faire |
| --- | --- | --- | --- | --- |
| DS-01 (ex D-01) | Catégorie de Caddy et `caddy-l4` | Dans le produit (P) | Versions, configuration et refus à éprouver par le laboratoire | Avis du laboratoire (Q-04) ; inventaire et maintenance (#74, #80) |
| DS-02 (ex D-02) | Catégorie de PostgreSQL | Dans le produit (P) | Le moteur tiers entre dans l'évaluation : version, configuration, rôles et correctifs. H-11 ne couvre plus que son isolement et son accès superutilisateur | Avis du laboratoire (Q-04) ; écarts #194 et #300 ; inventaire et maintenance (#74, #80) |
| DS-03 (ex D-03) | Authenticité des mises à jour d'agent | Paquets signés par l'éditeur avant le gel, installation contrôlée avec vérification de la signature, mise à jour automatique désactivée dans le profil évalué ; rien n'est revendiqué avant preuve | La vérification par l'agent n'est pas requise. La carte cite #39 : cette issue est close, la signature Windows à la livraison relève de l'ADR 0032 | Coupure à développer (DS-06, tranchée par l'humain) ; vérification et provenance à éprouver sur l'artefact (#12, #75, #291) ; avis du laboratoire (Q-06) |

**Réponses de l'humain.** Origine : cartes Sève de #63, #65 et #68, dont les réponses ont été transmises par le pilote Sève le 24 décembre 2026. Elles ne valent ni avis du CESTI ou du CCN, ni preuve : **rien de ce qu'elles retiennent n'est développé.** Une confirmation écrite de l'éditeur reste à verser au dossier.

| ID | Question | Réponse, citée | Ce qu'elle retient | Reste à faire |
| --- | --- | --- | --- | --- |
| DS-04 (ex D-04) | Interfaces exclues du profil et manière de les fermer | « Oui, je confirme les quatre » ; « Oui, les exclure toutes » ; « Oui, les trois » | Voir le détail ci-dessous | Développements et essais de #65 (TEST-26, TEST-27) ; avis du laboratoire sur le code laissé dans les images (Q-01 du document 16) |
| DS-05 (ex D-05) | Second facteur et authentification privilégiée | Voir le détail ci-dessous | Second facteur imposé par le produit, et non par une procédure | Développements et essais de #68 (TEST-08, TEST-09) |
| DS-06 | Manière de couper la mise à jour automatique (suite de DS-03) | « A + B : ce réglage, et le serveur retire aussi les routes de mise à jour » | **A** : réglage de l'agent, qui n'annonce plus la capacité et refuse l'ordre du serveur. **B** : le serveur retire les routes de mise à jour ; la carte prévoit de s'appuyer sur `RMM_PROFILE=cspn` | ADR, développements et preuves ci-dessous |

*Détail de DS-04.*

- **Quatre orientations confirmées** : seuls les agents Windows x86_64 sont admis dans le profil ; le mécanisme est un réglage explicite de l'instance, `RMM_PROFILE=cspn` ; les droits, sessions et jetons incompatibles sont invalidés avant l'activation, puis la coupure est vérifiée ; l'arrêt de ce qui tourne quand on coupe une fonctionnalité est traité à part (#57 close, reste suivi par #311). Hors du profil, le produit ne change pas.
- **Fonctions de l'offre hébergée exclues** : formulaires du site public, onboarding, signature Openapi, registres d'entreprises.
- **Trois règles d'activation et de sortie** : les jetons OAuth existants sont marqués invalides, sans suppression de leurs lignes ; toutes les sessions des opérateurs sont fermées à l'activation ; la sortie du profil est libre mais tracée, et l'instance n'est alors plus dans la configuration certifiée.
- **Ce que ces réponses ne couvrent pas** : l'exclusion de MCP, d'OAuth et des actions IA, de Stripe et du Feedback Hub vient de D-01 (option A), et l'auto-hébergement seul de D-05. Ces deux choix du document 16 restent « réponse de l'agent local, pas un accord humain » : **non confirmés**. L'inscription libre, apparue après la carte, n'est pas couverte non plus.

*Détail de DS-05.* Le profil complet est tenu par l'ADR de [#68](https://github.com/pulsemyit/Palmi/issues/68), en accès restreint jusqu'à la correction. **Rien n'en est codé.** Six points sont tranchés ; cinq se citent ici :

| Point | Réponse de l'humain, citée |
| --- | --- |
| Opérations qui exigent une preuve de second facteur | « Administration et actions de masse » |
| Comptes soumis au second facteur, lecteurs compris | « Obligatoire pour tous les comptes » |
| Portée d'un code | « 5 minutes, sauf validation IA » |
| Activité prise en compte avant la coupure d'une session inactive | « Aussi les saisies au terminal et au bureau » |
| Récupération d'un compte | « Opérateur du serveur et second administrateur » |

Le sixième, une décision de l'humain relayée par son agent local et non un clic de sa part, figure seulement dans l'ADR restreint. Le reste du profil (durées, forme de la preuve) vient de l'agent local et reste **non confirmé**.

*Ce que DS-06 demande de développer.* L'ADR précède le code.

| Barrière | Développement attendu | Point d'appui ou écart dans le code | Preuve attendue |
| --- | --- | --- | --- |
| A — agent | Clé de configuration, active par défaut pour ne pas changer le produit ; coupée, l'agent ne branche plus la mise à jour | `run_agent` reçoit déjà un paramètre `self_update`, vrai en dur pour le service (`crates/agent-windows-host/src/app.rs:56,177,199-208`) ; sans lui, la capacité n'est pas annoncée (`crates/agent/src/agent.rs:277-279`) | Capacité non annoncée ; ordre envoyé malgré tout : refus, aucun téléchargement, binaire inchangé |
| A — agent | Clé posée à l'installation et état visible de l'exploitant | `AgentConfig` ignore une clé inconnue (`crates/agent/src/config.rs:88-108`) : une faute de frappe laisserait la fonction active sans avertissement | Clé absente, coupée, mal écrite |
| A — agent | Sort d'une mise à jour déjà engagée et du service de reprise `rmm-agent-recovery` quand la clé est coupée | Le journal de mise à jour n'est relu que si la fonction est branchée (`crates/agent/src/agent.rs:195-196`) | Coupure pendant un essai : état final déterminé |
| B — serveur | Routes de publication, de campagne et de téléchargement par l'agent non montées dans le profil | `crates/server-api/src/lib.rs:221-244` ; `/packages/agent/…` (`crates/server-tasks/src/download.rs:84-87`) | 404 pour chaque rôle et pour un agent |
| B — serveur | Planificateur sans envoi d'ordre ; campagnes en cours closes avant l'activation | `crates/server-tasks/src/campaigns.rs:61-90` traite toute campagne en cours, quelles que soient les routes | Campagne ouverte avant l'activation : aucun ordre envoyé |
| B — console | Écrans de versions et de campagnes masqués | `apps/console/app/pages/agent-updates/index.vue`, `apps/console/app/pages/server/index.vue` | Aucun appel depuis la console |

**Point à trancher dans l'ADR.** Le catalogue `agent-releases` sert aussi à télécharger l'installeur Windows depuis la console (ADR 0015). Retirer ses routes de publication et de téléchargement supprime ce parcours dans le profil. C'est cohérent avec H-12, où l'agent vient du paquet remis, mais l'enrôlement depuis la console doit alors être adapté. La question est posée à l'humain : **non confirmé**.

Ces décisions relèvent du commanditaire et, pour le périmètre, du CESTI et du CCN. La cible sera révisée après chacune d'elles.

## 7. Matrice de conformité

La [matrice de preuves](09-matrice-exigences-preuves.md) relie exigences NOTE-09, exigences du CDC, fonctions, menaces, tests positifs et de refus, résultats disponibles et issues. Le [manifeste](13-manifeste-evaluation.json) ne comporte aucune empreinte de binaire inventée.

Avant approbation : confirmer le nom et les parties ; figer les versions ; confirmer par écrit DS-01 à DS-06 ; développer et prouver le profil (DS-04), l'authentification privilégiée (DS-05) et la coupure de la mise à jour automatique (DS-06) ; lever ou faire accepter les réserves RES-01 à RES-17 ; produire les résultats des essais sur le produit remis ; obtenir la revue technique signée puis la revue du CESTI. La version finale ne gardera que les propriétés démontrées dans la configuration retenue.
