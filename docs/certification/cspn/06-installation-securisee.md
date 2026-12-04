# Guide d'installation du profil candidat

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-INST-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Projet de guide ; recette indépendante non réalisée |
| Base de code | 1bdb78cfc7ba27d708d3f8c014b803f89af57077 |
| Pilote proposé | Exploitation, avec validation sécurité |

Ce document complète le [guide d'installation existant](../../exploitation/installation.md). Il définit les contrôles du profil proposé pour l'évaluation. Il ne rend pas les paramètres actuels automatiquement conformes à une cible et ne remplace pas les correctifs listés au [registre](14-registre-issues.md).

## 1. Choix de la plateforme

Profil à faire accepter : pile auto-hébergée sur hôte Linux dédié, console/API/serveur dans les images livrées, agent Windows x86_64. Le numéro précis de version Windows, sa mise à jour cumulative, Linux, Docker, navigateur et chaque image sera inscrit au manifeste. Ne pas utiliser « dernière version » comme identifiant de configuration.

Choisir deux organisations fictives A/B et des comptes distincts pour le banc. Ne pas enrôler des postes clients ni importer une base de production. Une installation de laboratoire doit permettre d'éprouver les refus sans interrompre une activité réelle.

Les composants maintenus par l'exploitant et ceux livrés dans les images doivent être distingués avec le laboratoire. Inclure les bibliothèques et services embarqués dans l'inventaire même lorsqu'ils viennent d'un tiers.

## 2. Réception et vérification des fournitures

1. Recevoir le manifeste, les guides, les sources et les artefacts par un canal convenu.
2. Vérifier l'identifiant de version, le commit et les SHA-256 des fichiers réellement reçus.
3. Vérifier les signatures de livraison avec une clé publique reçue par un canal indépendant, quand la fonction aura été implémentée.
4. Comparer les digests des images chargées aux digests approuvés. Un tag seul ne prouve pas l'identité de son contenu.
5. Conserver le procès-verbal de réception et les preuves ; ne pas conserver de secrets de production dans le dossier.

**Limite actuelle :** le contrôleur de mise à jour partagé par les agents Windows/Linux/macOS n'a pas de vérification de signature éditeur active. Les contrôles d'empreinte et de transport présents ne doivent pas être décrits comme une vérification d'origine éditeur indépendante. La signature native de distribution macOS et les contrôles de package/signataire/version d'Android sont des mécanismes distincts. La livraison candidate doit traiter ce point selon la décision de périmètre.

## 3. Préparation de l'hôte et du réseau

| Contrôle | Configuration / preuve attendue |
| --- | --- |
| Hôte dédié et maintenu | Version, patchs et accès d'administration inventoriés |
| Accès privilégiés | Comptes nominatifs, accès de secours séparé et tracé |
| DNS | Deux noms distincts console et agents, gérés par l'exploitant |
| Exposition | Seul Caddy publie les ports nécessaires ; aucun 5432, 3000, 8080, 8443 ou 9464 accessible hors réseau prévu |
| Plan opérateur | Liste CIDR restreinte et testée depuis un réseau autorisé et un réseau refusé |
| Plan agent | Trafic sortant des postes vers le nom agents ; pas de terminaison TLS intermédiaire |
| Proxy de confiance | Adresse interne de Caddy seule ; un X-Forwarded-For fourni par un client ne suffit jamais |
| Réseau interne | Pas de service tiers non maîtrisé, capture de flux et route documentées |
| Horloge | Source et seuil d'alerte définis, absence de dérive pendant essais |
| Conteneurs | Compte, capacités, écriture disque et limites vérifiés ; #36 reste à traiter |

Le fichier Compose actuel utilise un réseau commun et du HTTP interne pour API/console/JWKS. Le dossier doit justifier cette frontière ou définir la protection supplémentaire nécessaire ; ne pas déclarer tous les flux chiffrés.

## 4. Paramètres du profil proposé

Les noms ci-dessous existent dans la configuration. Les valeurs sont des prescriptions de préparation, pas un profil automatiquement appliqué par le produit.

| Paramètre / famille | Valeur ou politique proposée | Vérification |
| --- | --- | --- |
| RMM_DOMAIN, RMM_CONSOLE_URL | Domaine du banc, URL HTTPS | Aucune URL publique en clair ; certificat et nom validés |
| RMM_CONSOLE_ALLOWED_CIDRS | Liste explicite des réseaux d'administration | Vide signifie actuellement non restreint, donc interdit pour ce profil |
| RMM_TRUSTED_PROXIES | Caddy uniquement, valeur effective contrôlée | Requêtes avec en-têtes forgés refusées |
| RMM_MCP_RESOURCE et accès IA | Désactivés pour la première proposition | La variable vide seule ne prouve pas la disparition d'OAuth ; voir #56 |
| RMM_FEEDBACK_* | Absents | Aucun chargement de script tiers ni appel sortant |
| STRIPE_* et RMM_BILLING_PLANS | Absents en auto-hébergement | Routes et fonctions de facturation inactives |
| Téléchargements publics Android | Désactivation ou filtrage explicite à réaliser si exclus | Examiner API et Caddy, pas uniquement le menu |
| RMM_AUDIT_RETENTION_DAYS | Durée décidée selon besoins du banc et contrat | Tester purge, droits et conservation hors serveur |
| RMM_METRICS_LISTEN | Réseau de supervision isolé ou vide | Absence de route publique |
| Images RMM_*_IMAGE | Digests approuvés pour le paquet final | Concordance avec le manifeste et preuves de build |
| SMTP_* | Relais maîtrisé, transport et credentials documentés | Invitation/récupération réelles sur comptes de test |

## 5. Secrets et amorçage

Utiliser le script generate-secrets.sh et le mécanisme d'amorçage documenté, avec fichiers protégés. Les mots de passe et jetons passent par l'entrée standard ou des fichiers à droits restreints ; ils ne sont pas inclus dans les arguments d'une commande, les captures d'écran ou les pièces jointes de cette évaluation.

Contrôler les permissions effectives de .env et du dossier amorcage, les propriétaires des volumes server-data et packages-data, et les secrets Better Auth/DB. Le contexte de construction Caddy doit exclure les copies de .env et le dossier amorcage (#37). Ne pas lancer un build après amorçage avant d'avoir traité ou compensé ce point.

Créer un administrateur d'instance nominatif. Créer ensuite les organisations et les comptes de rôle différents. Activer TOTP sur tous les comptes privilégiés du banc ; l'obligation technique et les voies de récupération restent un travail du profil MFA. Supprimer les comptes et données de démonstration ; vérifier qu'aucun chemin seed n'est utilisé en exploitation.

## 6. Base et services

Le déploiement actuel crée un rôle rmm non superutilisateur mais propriétaire de la base, partagé par console et serveur. Les migrations tournent avec ces capacités. La séparation runtime/migrations et les permissions minimales sont le travail de #22 ; les schémas distincts ne constituent pas une séparation des privilèges SQL.

Consigner : migrations appliquées, rôle utilisé, grants, utilisateur de chaque conteneur, volumes montés et exposition réseau. Vérifier les sondes de disponibilité et de vivacité. Ne pas ouvrir les ports internes pour contourner un problème de proxy pendant la recette : corriger la configuration et conserver le journal de l'écart.

## 7. Enrôlement d'un agent

L'installateur doit correspondre à la version et à l'architecture choisies. L'opérateur récupère l'empreinte du certificat serveur par un chemin de confiance et compare celle utilisée par l'agent. Le jeton d'enrôlement possède une durée et un nombre d'usages limités.

Vérifier après installation : identité unique du poste, organisation et groupe attendus, permissions de configuration/clé/exécutable, compte du service, absence d'écoute réseau entrante, effacement ou invalidation du jeton d'amorçage. Sur Windows, contrôler réellement DACL et DPAPI dans le contexte SYSTEM ; un fichier de recette historique ne suffit pas.

Tester un jeton expiré, révoqué et épuisé sur des postes de test. Vérifier qu'un poste inconnu n'est pas silencieusement adopté dans la mauvaise organisation. Les tests de signature et d'empreinte ne doivent jamais utiliser les clés de production.

## 8. Recette de mise en service

Exécuter le [plan d'essais](08-plan-evaluation-et-recette.md), en particulier : rôle viewer, appels directs interdits, C3 A/B, XFF forgé, révocation en session, mise à jour corrompue, journalisation, quotas et sauvegarde/restauration.

Critères de refus du profil : artefact non identifiable, fonction exclue encore accessible sans maîtrise, secret dans un journal, option d'authentification contournant la politique, défaut de séparation inter-organisations ou absence de preuves de restauration. Le responsable produit décide de la suite sur des résultats consignés ; le laboratoire reste responsable de son évaluation.

## 9. Sauvegarde et reprise

Appliquer le [guide existant](../../exploitation/sauvegarde.md) pour les archives chiffrées de base, configuration, paquets et matériel cryptographique. Conserver séparément les clés privées age et la copie de confiance de la clé publique de signature.

Le profil propose d'interdire le contournement de signature et de vérifier la fraîcheur de la sauvegarde avant toute reprise (#34/#35). Une signature valide ne prouve pas que le contenu constitue le dernier état autorisé.

Répéter la restauration sur une pile vierge distincte. Restaurer l'identité applicative Ed25519 du serveur et sa paire clé/certificat TLS avant le premier démarrage du serveur ; lorsque le certificat est fourni par des fichiers externes, les rétablir à l'emplacement configuré. Vérifier les deux identités avant reconnexion des agents, puis les données et le parc. Le résultat historique du 28 novembre ne prouve pas la recette de la future version candidate.

## 10. Procès-verbal de remise

Documenter l'installateur, le relecteur indépendant, les dates, le SHA, les digests, les versions OS, les contrôles réussis/échoués/non exécutés, les exceptions et le lien du rapport. Fournir une configuration expurgée et ses empreintes ; transférer les secrets de test par un canal séparé. La procédure de désinstallation et de destruction des données du banc doit être prévue.
