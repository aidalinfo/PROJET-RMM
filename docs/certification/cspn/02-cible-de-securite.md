# Cible de sécurité — PROJET-RMM

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-ST-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Projet éditeur, non approuvé, non déposable en l'état |
| Base de description | Version déclarée 0.9.0, commit 1bdb78cfc7ba27d708d3f8c014b803f89af57077 |
| Commanditaire proposé | Pulse myIT ; personne morale, adresse et signataire à confirmer |
| Concepteur déclaré dans le dépôt | Aidalinfo / Pulse myIT ; identité juridique à confirmer |
| Pilotes proposés | Responsable produit et responsable sécurité, à nommer |
| Validation | Éditeur, CESTI puis Centre de certification national selon le processus applicable |

Cette cible décrit le produit observé et un profil candidat. Les exigences proposées ne sont pas présentées comme déjà implémentées. Les limites indiquées ci-dessous interdisent de présenter cette révision comme une cible acceptée par l'ANSSI. Sa structure sera confrontée au texte intégral de NOTE-09 v1.0 et aux exigences applicables de CER-P-01 v7.0 avant dépôt ; voir [référentiel](01-referentiel-et-livrables.md).

## 1. Produit à évaluer

### 1.1 Désignation et livraison

PROJET-RMM est une plateforme d'administration de parcs à distance, publiée sous AGPL-3.0-only. Le nom commercial définitif n'est pas arrêté dans le README. La version 0.9.0 est une référence de lecture du code ; elle n'est pas désignée automatiquement comme version à certifier.

Le produit comprend la console Nuxt/Better Auth, le binaire serveur Rust réunissant les services API, gateway, relais et planificateur, et les agents de postes. Il distribue également les scripts d'installation, les migrations et une configuration Docker Compose avec Caddy et PostgreSQL. Les versions embarquées de bibliothèques et d'images doivent être identifiées dans le manifeste final.

| Composant | Base observée | Configuration candidate initiale | Preuve à compléter |
| --- | --- | --- | --- |
| Console | apps/console, version 0.9.0 | Image Linux amd64, authentification locale | Digest de l'image finale |
| Serveur | crates/server et server-* ; version workspace 0.9.0 | Image Linux amd64, une instance | Digest et liste des options compilées |
| Agent | crates/agent, agent-windows et agent-windows-host | Windows x86_64, service privilégié | SHA-256, signature et version du binaire installé |
| Proxy | deploy/compose/caddy, Caddy et module layer4 | Configuration livrée avec la pile | Digest, versions des modules, fichier effectif |
| Base | PostgreSQL, schémas auth et rmm | Instance dédiée à cette pile | Version corrective, digest, migrations appliquées |
| Installation et maintenance | deploy/compose, deploy/backup, build, tools/release | Versions accompagnant la livraison | Empreintes des scripts et des guides |
| Autres agents | Linux, macOS, Android présents dans le dépôt | Variantes à présenter au CESTI ; aucune couverture implicite | Décision de périmètre et tests de séparation |
| Fonctions MCP/IA | OAuth, outils de lecture et d'action, assistance visuelle | Désactivation proposée pour le premier profil, à démontrer | Éligibilité CCN et preuve d'absence d'interface active |

**Règle de périmètre :** la proposition Windows n'autorise pas à omettre des fonctions serveur Android, IA, OAuth ou de téléchargement restant accessibles. Un composant présent dans l'artefact ou contribuant à une protection revendiquée doit être décrit, puis traité selon la décision du laboratoire.

### 1.2 Concepteurs et catégories

Le dépôt attribue les droits à Aidalinfo / Pulse myIT. Les sous-traitants, contributions significatives et composants tiers sont à inventorier dans la version livrée. Les domaines envisagés sont logiciel, web et cryptographie ; le laboratoire et le CCN confirment les domaines exacts. La note relative au contrôle d'accès physique ne doit pas être appliquée au seul motif que le produit possède un RBAC.

Sources produit : [README](../../../README.md), [CDC](../../CDC.md), [Cargo.toml](../../../Cargo.toml), [console/package.json](../../../apps/console/package.json).

### 1.3 Usage attendu

Des opérateurs authentifiés administrent des équipements appartenant à des organisations distinctes : inventaire, bureau distant, terminal, scripts, transfert de fichiers, déploiement de paquets et correctifs, lecture des journaux Windows. Les services de l'agent s'exécutent avec les privilèges nécessaires à ces opérations ; le contrôle des autorisations au niveau serveur est donc déterminant.

Le produit vise notamment un prestataire administrant plusieurs clients. Une compromission d'un compte d'organisation ou d'un agent ne doit pas permettre d'atteindre les ressources d'une autre organisation. Un administrateur d'instance ou de l'hôte dispose de pouvoirs plus larges, explicitement décrits ci-dessous.

Le serveur et le relais traitent les échanges en clair après terminaison de leurs canaux. Cette cible ne revendique pas un chiffrement de bout en bout protégeant les données contre le serveur RMM lui-même.

### 1.4 Configuration et environnement d'emploi

Le profil proposé est une installation auto-hébergée, sur hôte Linux dédié, avec la pile Compose livrée. Le système Windows, le navigateur, le système hôte, Docker et leur état de correctifs restent à figer. Les paramètres et services fournis dans les images demeurent dans l'inventaire de l'évaluation : leur origine tierce ne les rend pas automatiquement « de confiance ».

| Élément du système | Dans le produit candidat | Environnement de confiance | Attaquant potentiel / justification |
| --- | --- | --- | --- |
| Console, API, gateway, relais, tâches, agent Windows | Oui, versions à figer | Non | Interfaces testées par le laboratoire |
| Caddy, configuration livrée, runtime des images et dépendances embarquées | Oui dans l'inventaire de la livraison ; frontière à confirmer | Non par simple convention | Tout composant livré et non maîtrisé doit être considéré |
| PostgreSQL livré et schémas | Inclus dans la configuration à examiner | Statut détaillé à faire accepter | Le rôle runtime est propriétaire de la base aujourd'hui ; #22 |
| Hôte Linux et moteur de conteneurs maintenus par l'exploitant | Non, si accepté par le CESTI | H-01 | Accès privilégié réservé aux administrateurs de confiance |
| Windows maintenu par l'exploitant | Non, si accepté par le CESTI | H-02 pour le noyau et les administrateurs autorisés | Utilisateur local sans privilège : A-04 |
| Navigateur et poste d'administration | Non | H-03 pour le poste administré | Contenus et ressources d'une machine distante restent non fiables |
| Internet, réseau client et équipements de transit | Non | Non | A-01 ; interception, altération, rejeu et saturation |
| Serveur SMTP choisi par l'exploitant | Non | H-04, à justifier | Compromission du courrier doit entrer dans l'analyse de récupération |
| Client OAuth et agent IA | Fonction conditionnelle, à cadrer | Jamais supposé garant de la sécurité | A-06 ; une réponse d'IA ne décide pas d'un droit |
| Poste distant déjà compromis | Agent dans le produit, OS dans l'environnement | Non pour les données émises par le poste | A-05 ; préserver autres organisations et disponibilité serveur |
| Chaîne de construction et distribution éditeur | Processus et interfaces documentés | H-05, portée limitée à valider | Risque de substitution de livraison traité par T-05 |

Ces catégories doivent être rendues mutuellement exclusives pour chaque composant effectivement livré dans la cible finale ; les lignes « à confirmer » sont des décisions ouvertes, non des hypothèses acquises.

### 1.5 Dépendances et maintenance

Les composants Rust sont verrouillés dans Cargo.lock ; les composants TypeScript dans pnpm-lock.yaml. Les Dockerfiles épinglent plusieurs images de base par digest. Des outils et paquets de construction restent obtenus lors du build, ce qui doit être caractérisé. Les bibliothèques C/C++ (notamment cryptographie et vidéo) font partie de l'inventaire : le langage majoritaire Rust n'est pas une garantie d'absence de code natif.

La [gestion de configuration](10-configuration-et-livraison.md) définit comment figer les dépendances réellement compilées, leurs options, leurs versions et leurs correctifs. Un inventaire de lockfiles ne vaut pas SBOM d'un binaire particulier. L'inventaire final devra indiquer pour chacune son état de maintenance, l'existence de versions plus récentes, les correctifs disponibles et les modifications locales éventuelles. Ces informations restent à établir à la date du gel ; aucune absence de vulnérabilité connue n'est déduite des seules versions lues.

## 2. Problème de sécurité

### 2.1 Biens sensibles

| ID | Bien | Propriétés recherchées | Localisation |
| --- | --- | --- | --- |
| B-01 | Droits d'administration des parcs | Authenticité, intégrité, disponibilité | Sessions, JWT, RBAC, tâches et agents |
| B-02 | Secrets d'authentification et clés | Confidentialité, intégrité, disponibilité contrôlée | Better Auth, stockage agent/serveur, sauvegardes |
| B-03 | Données des organisations | Confidentialité, intégrité, séparation | Base, fichiers, sorties de commandes, écran et inventaire |
| B-04 | Instructions et logiciels exécutés | Authenticité, intégrité, fraîcheur | API, files de tâches, dépôt, agent |
| B-05 | Traces d'administration | Attribution, intégrité, disponibilité | Journaux d'audit, enregistrements et exports |
| B-06 | Disponibilité du service RMM et des postes | Disponibilité, bornage des ressources | Gateway, relais, décodeurs, planificateur, agents |
| B-07 | Version/configuration du produit | Authenticité, intégrité, identifiabilité | Images, binaires, migrations, manifeste et guides |
| B-08 | Identités et politiques d'organisation | Intégrité, séparation, révocation | Membres, machines, groupes et autorisations |

### 2.2 Utilisateurs et autres acteurs

| ID | Acteur | Confiance et pouvoirs |
| --- | --- | --- |
| A-01 | Tiers réseau non authentifié | Attaquant potentiel ; accès aux interfaces exposées |
| A-02 | Membre viewer ou technician d'une organisation | Attaquant potentiel au-delà de ses droits et de son organisation |
| A-03 | Owner ou admin d'organisation | Confiance limitée à son mandat ; aucune confiance inter-organisations |
| A-04 | Utilisateur local standard d'un poste administré | Attaquant potentiel contre le service privilégié et les assistants de bureau |
| A-05 | Agent/poste compromis d'une organisation | Attaquant potentiel contre le serveur et les autres postes |
| A-06 | Client OAuth, système automatisé ou agent IA | Non fiable ; objectif de bornage par utilisateur, organisation, client et action approuvée. Le lien au client OAuth reste à compléter et à éprouver, voir #66. |
| A-07 | Administrateur d'instance et de l'infrastructure | De confiance pour la configuration et le stockage ; périmètre de cette hypothèse à valider |
| A-08 | Équipe de livraison et opérateur des clés | De confiance pour les opérations autorisées ; séparation et preuves de livraison requises |
| A-09 | Fournisseurs de mise à jour et de dépendances | Risque de chaîne d'approvisionnement ; inventaire, vérification et veille |
| A-10 | Auditeur des traces | Lecture limitée selon droits ; les traces ne doivent pas lui révéler des secrets inutiles |

L'éditeur n'a pas, dans cette proposition auto-hébergée, de droit d'administration distant permanent supposé. Les interfaces de publication d'agents, les registres d'images et les mises à jour restent à décrire avec les droits de leurs opérateurs.

### 2.3 Mesures environnementales

| ID | Type | Mesure exigée dans le profil proposé | Responsable |
| --- | --- | --- | --- |
| H-01 | IT/organisation | Hôte et moteur de conteneurs maintenus, réseau interne isolé, accès privilégiés nominatifs | Exploitant |
| H-02 | IT | OS des postes supporté, correctifs installés, installation de l'agent par un administrateur autorisé | Exploitant client |
| H-03 | IT/personnel | Poste d'administration dédié ou maîtrisé, navigateur maintenu, pas d'usage depuis une machine dont une IA prend le contrôle | Organisation |
| H-04 | IT | Canal SMTP de confiance, comptes de messagerie administrateurs protégés, récupération de compte contrôlée | Exploitant |
| H-05 | Organisation | Sources revues et artefacts remis identifiés ; clés de livraison gérées séparément | Éditeur |
| H-06 | Physique | Accès physique aux serveurs et sauvegardes limité aux personnes autorisées | Exploitant |
| H-07 | IT | Horloge fiable et surveillance de dérive ; les durées des JWT et des preuves en dépendent | Exploitant |
| H-08 | Organisation | Revue des habilitations, départs traités, comptes d'urgence séparés et contrôlés | Responsable sécurité |
| H-09 | IT | Sauvegardes chiffrées, clés de récupération conservées séparément, restauration testée | Exploitant |
| H-10 | Organisation | Mise à jour des vulnérabilités applicable à la version et au périmètre | Éditeur et exploitant |

Une mesure d'environnement ne doit pas éliminer artificiellement un attaquant représentatif, par exemple en supposant tous les techniciens de tous les clients infaillibles. Les compensations temporaires et leur portée figurent dans le registre d'écarts.

### 2.4 Menaces

| ID | Menace | Acteurs / biens | Interfaces concernées | Protection visée |
| --- | --- | --- | --- | --- |
| T-01 | Usurpation de compte ou de session opérateur | A-01/A-02, B-01/B-02 | HTTPS console, Better Auth, OAuth, API et WebSocket | FS-01, FS-02, FS-09 |
| T-02 | Franchissement d'organisation ou de rôle | A-02/A-03/A-05, B-03/B-08 | API, dépôts SQL, tâches, relais et transfert de machine | FS-02, FS-03 |
| T-03 | Usurpation d'agent, de serveur ou rejeu | A-01/A-05, B-01/B-04 | Écouteur agent, enrôlement et messages de poignée de main | FS-04, FS-05 |
| T-04 | Exécution ou session poursuivie après retrait d'un droit | A-02/A-06, B-01/B-04 | API, OAuth, sessions de relais, tâches et grants de téléchargement | FS-02, FS-06 |
| T-05 | Substitution de version ou de paquet, retour à un état vulnérable | A-01/A-09, B-04/B-07 | Publication, téléchargement, installation, mise à jour et restauration | FS-07, FS-10 |
| T-06 | Escalade locale via agent ou assistant de session | A-04, B-01/B-03 | Fichiers d'état, répertoire d'installation, PTY et IPC des helpers | FS-06, contrôle des interfaces locales |
| T-07 | Altération, perte ou attribution erronée d'une trace | A-02/A-03, B-05 | Mutations API, audit console/SQL, relais, enregistrements et exports | FS-08 |
| T-08 | Saturation, messages disproportionnés ou erreurs de décodage | A-01/A-05, B-06 | Connexions gateway, messages agent, médias, API et stockage des traces | FS-11 |
| T-09 | Contournement du consentement ou des bornes d'une action IA | A-06, B-01/B-03/B-04 | OAuth/MCP, demandes IA, approbation console et poste contrôlé | FS-06 et FS-12 conditionnelle |
| T-10 | Compromission de secrets via configuration ou sauvegarde | A-01/A-04/A-09, B-02/B-07 | Secrets disque, contextes de construction, journaux et archives importées | FS-09, FS-10 |
| T-11 | Mise en service d'une configuration non conforme à la cible | Erreur d'exploitation, B-01/B-07 | Amorçage, variables, proxy, routes facultatives et mise à jour | FS-09 et guides contrôlés |

Le [registre de menaces](05-menaces-et-risques.md) précise scénarios défensifs, effets, mesures existantes, lacunes et preuves. Il ne constitue pas un atelier EBIOS Risk Manager réalisé.

## 3. Fonctions de sécurité revendicables après vérification

| ID | Fonction | Mécanisme observé | Limite au commit étudié |
| --- | --- | --- | --- |
| FS-01 | Authentification opérateur | Better Auth, mots de passe, TOTP disponible, sessions | MFA non imposée à tous les comptes ; récupération et assurance de session à éprouver |
| FS-02 | Autorisations | Capacités côté serveur, JWT signé, filtres et politiques | Révocation des jetons/sessions et acteur réel en usurpation à préciser |
| FS-03 | Séparation des organisations | OrgScope et filtrage des dépôts, tests C3 | Transfert de machine et tâches antérieures #2 ; couverture #19 |
| FS-04 | Canal et identité agent/serveur | TLS 1.3, empreinte du certificat, défis Ed25519 | Ce n'est pas un mTLS X.509 ; rotation et compromis à documenter |
| FS-05 | Enrôlement | Jetons hachés, limites de temps/usages, consommation transactionnelle | Tests d'usage concurrent, révocation, reprovisionnement à conserver |
| FS-06 | Sessions et opérations distantes contrôlées | Capacités, relais, modes de consentement, arrêt | Actions IA #49/#57 et interfaces locales #52/#60 à traiter |
| FS-07 | Vérification de mise à jour | Agents Windows/Linux/macOS : SHA-256, téléchargement sur TLS épinglé, essai et retour arrière. Android : contrôle du nom de package, du signataire et de la progression du versionCode. | SignaturePolicy désactivée dans le cœur des agents de bureau : aucune vérification de signature éditeur par ce contrôleur. Une signature native de distribution macOS ne remplace pas ce contrôle. Android doit être évalué séparément. |
| FS-08 | Traçabilité | Événements transactionnels pour une partie du cœur, tables avec gardes | Pas de preuve de non-répudiation contre propriétaire de base ; omissions et bornes à traiter |
| FS-09 | Configuration et secrets | Génération d'aléa, fichiers protégés, DPAPI Windows, restrictions IP | Valeurs permissives/HTTP interne à caractériser, MFA et profil durci à figer |
| FS-10 | Sauvegarde/restauration | age, manifeste signé, empreintes et restauration séparée | Fraîcheur #35, contournement de signature #34, recette externe ouverte |
| FS-11 | Résistance aux entrées hostiles | Bornes du protocole, délais, limites et tests existants | Gateway, audit, enregistrements et décodeurs #3/#4/#5/#31/#51/#54 |
| FS-12 | Accès automatisé conditionnel | OAuth/MCP, demandes et approbations | Non revendiquée avant cadrage CCN et résolution des écarts IA |

Les algorithmes et protections de clé sont décrits dans [le dossier cryptographique](04-mecanismes-cryptographiques.md). La présence d'un algorithme standard ne vaut pas validation de sa construction ou de ses paramètres.

### Argumentaire de couverture à valider

Les lignes suivantes expliquent le rôle attendu des fonctions ; elles ne certifient pas la couverture effective. Les écarts figurent ci-dessus, dans les issues et dans la matrice des preuves.

| Menaces | Justification des fonctions et conditions |
| --- | --- |
| T-01 | FS-01 établit l'identité, FS-02 borne les droits et FS-09 restreint les chemins d'accès d'A-01/A-02. H-03/H-04/H-07/H-08 sont nécessaires pour le poste, la récupération, le temps et la gestion des comptes. Le profil de facteur et sa révocation restent à démontrer. |
| T-02 | FS-02 vérifie la capacité et FS-03 rattache chaque ressource et action à l'organisation d'A-02/A-03/A-05. Les changements de rattachement et les tâches asynchrones doivent conserver ce lien ; H-01 ne dispense pas de ces contrôles. |
| T-03 | FS-04 lie la connexion au certificat épinglé et aux identités applicatives, puis FS-05 contrôle l'entrée initiale d'un agent. H-02/H-05/H-09 couvrent installation, fourniture de confiance et reprise ; les nonces, la séparation des rôles et les rotations doivent être éprouvés contre A-01/A-05. |
| T-04 | FS-02 doit appliquer les retraits d'habilitation d'A-02/A-06 ; FS-06 doit les répercuter aux sessions et opérations en cours selon une borne approuvée. H-07/H-08 soutiennent ce contrôle sans remplacer une invalidation technique. |
| T-05 | FS-07 doit vérifier l'artefact autorisé et FS-10 l'état restauré face à A-01/A-09. H-05/H-09/H-10 encadrent la publication et la reprise. La signature indépendante et la politique de versions doivent être décidées et implémentées avant revendication. |
| T-06 | FS-06 et la médiation locale doivent empêcher A-04 d'obtenir une capacité réservée au service. H-02 suppose un noyau maintenu, pas l'honnêteté de tous les utilisateurs locaux. Les garanties des chemins, descripteurs et helpers restent propres à chaque OS. |
| T-07 | FS-08 doit relier acteur réel, organisation, opération et résultat, puis préserver la consultation et la conservation. H-01/H-07/H-08 définissent les administrateurs de confiance et l'horodatage ; une preuve contre un administrateur de base exige un dispositif supplémentaire à définir. |
| T-08 | FS-11 borne chaque étape accessible à A-01/A-05, y compris avant authentification et dans le stockage. H-01 apporte la capacité réseau/hôte déclarée ; aucune disponibilité sous une charge illimitée n'est revendiquée. |
| T-09 | FS-06 doit assurer une décision humaine maîtrisée et un arrêt effectif ; FS-12 doit lier l'action aux droits de son client A-06. H-03 sépare le poste d'approbation du poste contrôlé. Cette fonction demeure conditionnelle à l'éligibilité et aux corrections. |
| T-10 | FS-09 contrôle accès et exposition des secrets, FS-10 leur sauvegarde/restauration. H-01/H-02/H-06/H-09 définissent les administrateurs, droits et protections physiques ; elles n'excluent pas A-04 ni les erreurs de distribution d'A-09. |
| T-11 | FS-09 et les guides doivent permettre d'identifier et de refuser une configuration incompatible avec la cible. H-01/H-05/H-08/H-10 organisent configuration et changements ; le test des options exclues et la recette par un tiers apportent la preuve attendue. |

Les dépendances qui réalisent ces fonctions sont inventoriées dans les documents [03](03-architecture-et-flux.md), [04](04-mecanismes-cryptographiques.md) et [10](10-configuration-et-livraison.md). Leur périmètre, leur maintenance et leurs paramètres sont à figer dans le [manifeste](13-manifeste-evaluation.json) ; le choix d'une bibliothèque ne constitue pas un argument suffisant de couverture.

## 4. Surface d'attaque et interfaces

| Interface | Exposition réelle/proposée | Rôle et exigences de vérification |
| --- | --- | --- |
| TCP 443 console | Réseaux opérateurs autorisés | Pages, Better Auth, API, WebSocket, OAuth et téléchargements publics à inventorier |
| TCP 443 agents, SNI distinct | Réseaux des agents ; passage TCP vers 8443 | Authentification, contrôle, relais et téléchargements |
| TCP 80 Caddy | Besoin ACME/redirection à documenter | Aucune fonction métier ni secret transmis |
| HTTP interne 8080 / 3000 | Réseau de conteneurs seulement | API opérateur, console et JWKS ; frontières réelles et confiance du proxy |
| PostgreSQL 5432 | Réseau interne seulement | Comptes runtime et migrations ; droits précis |
| Métriques 9464 | Réseau de supervision isolé | Pas de secret ni de commande ; pas de publication externe |
| CLI d'administration | Hôte réservé aux administrateurs de confiance | Amorçage, reprise de liste d'IP, transfert de machine |
| Fichiers et stockage agent | SYSTEM/root et utilisateur local | Permissions, liens, remplacement, intégrité de l'exécutable |
| Assistants de bureau et IPC | Session locale utilisateur | Authentification de l'appelant, contrôle des dimensions et messages |
| Artefacts importés et paquets | Interface de publication et déploiement | Provenance, intégrité, versions, signatures et quotas |
| Sauvegardes importées | Exploitant sur pile de restauration | Authenticité, ancienneté, choix des images et reprise des identités |
| Sorties/écrans d'un poste | Entrées d'un agent potentiellement hostile | Décodage, mémoire, rendu HTML, export CSV et traçabilité |
| SMTP, registres, services facultatifs | Sortant conditionnel | Finalité, domaines, authentification et absence de dépendance cachée |

Le détail des flux, les références de code et les interfaces MCP figurent dans [03](03-architecture-et-flux.md). Ce tableau doit être rapproché de l'OpenAPI généré, des routeurs hors OpenAPI et des routes Nitro ; une simple liste des écrans ne suffit pas.

## 5. Fonctions désactivées et non évaluées proposées

| Fonction/variante | Position proposée | Preuve indispensable |
| --- | --- | --- |
| Agent Linux/macOS/Android | Pas de couverture initiale revendiquée | Absence de binaires dans le paquet évalué et conséquences serveur examinées |
| MCP, OAuth des clients MCP, actions IA et visuel | Désactivation du premier profil, sous réserve d'accord | Vérifier API REST, OAuth, discovery, UI, sessions existantes et stockage ; #56 montre qu'une variable ne suffit pas |
| Facturation Stripe | Désactivée en auto-hébergement | Trois paramètres absents, routes inactives, absence de communication |
| Feedback Hub | Désactivé | Aucun script tiers injecté, aucun appel sortant |
| Téléchargements publics Android | Désactivation/filtrage à réaliser si exclus | Leur présence dans Caddy et l'API doit être traitée, y compris les ressources statiques |
| Débogage, seeds et comptes de démonstration | Absents de la livraison | Vérification du build et des chemins de démarrage |

Ces décisions ne sont pas acquises. Si la désactivation complète demande un changement, le changement et ses tests précèdent l'acceptation du profil.

## 6. Matrice de conformité et éléments encore à approuver

La [matrice de preuves](09-matrice-exigences-preuves.md) relie les fonctions, menaces, exigences du CDC, tests et issues. Le [manifeste](13-manifeste-evaluation.json) ne comporte aucune empreinte de binaire inventée : les artefacts non construits restent absents.

Avant approbation : confirmer le nom et les parties ; figer tous les numéros de version ; faire accepter les hypothèses ; arbitrer la signature des mises à jour, les variantes et l'IA ; établir le statut cryptographique ; fournir les résultats des essais sur le produit remis. La version finale de cette cible ne gardera que des propriétés réellement démontrées dans la configuration retenue.
