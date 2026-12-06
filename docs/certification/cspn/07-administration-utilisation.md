# Guide d'administration et d'utilisation sécurisées

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-ADMIN-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Projet à rejouer sur les artefacts candidats |
| Base | 1bdb78cfc7ba27d708d3f8c014b803f89af57077 |
| Pilote proposé | Exploitation et responsable sécurité |

## 1. Responsabilités et limites

L'administrateur d'instance maîtrise les paramètres globaux et la livraison ; l'administrateur d'organisation gère son périmètre ; le technicien exécute les opérations autorisées ; le viewer consulte. Un poste distant, ses fichiers, son écran et ses réponses doivent être considérés comme des entrées non fiables.

Le présent guide complète les pages utilisateur du dépôt. Il donne le sens des contrôles et les preuves attendues. Les fonctions proposées comme absentes du profil candidat doivent être réellement désactivées et testées.

## 2. Droits applicatifs observés

Matrice issue de crates/server-core/src/authz.rs, à confronter à la couche Better Auth et aux fonctionnalités activées. Il existe 20 capacités au commit étudié ; un rôle n'est pas un droit inconditionnel sur toutes les machines.

| Groupe de capacités | Owner | Admin | Technician | Viewer |
| --- | --- | --- | --- | --- |
| Voir machines et lire journaux hors Security | Oui | Oui | Oui | Oui |
| Commandes, terminal et bureau distant | Oui | Oui | Oui | Non |
| Paquets, correctifs, transferts et bibliothèque de scripts | Oui | Oui | Oui | Non |
| Jetons d'enrôlement | Oui | Oui | Oui | Non |
| Structure du parc et gestion des machines | Oui | Oui | Non | Non |
| Journal Security, audit, listes IP | Oui | Oui | Non | Non |
| Membres, accès IA, enregistrements et fonctionnalités | Oui | Oui | Non | Non |
| Configuration de page de téléchargement | Oui | Oui | Non | Non |
| Facturation | Oui | Non | Non | Non |

Les opérations portant sur les owners ont des gardes supplémentaires. La matrice doit être testée par appels directs API et console, y compris les refus. La faculté donnée au technician de créer des jetons d'enrôlement mérite une validation explicite du responsable du parc.

## 3. Comptes et authentification

Utiliser des comptes nominatifs distincts pour les opérations courantes, les privilèges élevés et le secours. Le profil de préparation impose l'activation TOTP sur les comptes privilégiés du banc, mais l'absence actuelle d'obligation technique doit être traitée avant de la revendiquer.

La réauthentification récente doit refléter l'événement réel de vérification, pas seulement la date de création d'une session. Vérifier le traitement des codes de secours, de la désactivation TOTP, des réinitialisations et des invitations. Ne pas considérer la restriction d'IP comme un second facteur d'authentification.

À l'arrivée d'une personne : justifier le rôle et l'organisation, vérifier son identité par un canal défini, lui faire terminer personnellement son accès et enrôler son facteur. Au départ ou changement de rôle : retirer les droits, révoquer sessions et délégations, puis vérifier les connexions actives. Les JWT API ont une durée déclarée de 5 minutes et une marge de vérification de 10 secondes ; la borne d'accès effective, notamment sur WebSocket et OAuth, doit être mesurée avant engagement.

## 4. Opérations sur les machines

Avant toute action : sélectionner l'organisation et le poste, vérifier l'identité et le résultat attendu, choisir les privilèges minimaux disponibles, conserver la référence d'intervention.

Lorsqu'une machine change d'organisation, les tâches, autorisations, sessions et liens produits antérieurement doivent être revalidés. L'issue #2 interdit de considérer un simple changement de colonne organization_id comme une preuve suffisante. Prévoir une fenêtre sans tâche active tant que le correctif et sa recette ne sont pas acquis.

Désactiver une machine en cas de perte ou de suspicion et tester les nouvelles connexions autant que celles déjà ouvertes (#17/#18). La suppression logique, la rétention des historiques et les conditions de réenrôlement doivent être expliquées au client.

## 5. Terminal, scripts, paquets et bureau distant

Ne lancer que des scripts et paquets dont l'origine, la version, les paramètres et le périmètre sont identifiés. Le journal doit permettre de retrouver les paramètres réellement exécutés, même si la bibliothèque est modifiée ensuite (#58).

Le consentement utilisateur est configurable par groupe : demande, notification ou absence de demande selon le choix du produit. Le profil retenu et les exceptions doivent être approuvés par le responsable du parc, puis éprouvés avec utilisateur présent, absent et session verrouillée.

Un bouton de désactivation ne doit jamais empêcher l'arrêt d'une opération déjà engagée (#57). Définir les droits d'arrêt d'urgence indépendamment de la faculté d'en lancer une nouvelle.

L'enregistrement de terminal peut contenir des données sensibles. Définir l'accès, la durée de conservation et l'information des utilisateurs ; vérifier les bornes, l'état dégradé et les événements de troncature (#51/#55). Il ne remplace pas l'audit d'attribution.

## 6. Accès MCP/IA

Pour la première configuration proposée, les accès IA restent désactivés jusqu'à validation du périmètre. Une absence de menu ou une variable RMM_MCP_RESOURCE vide ne prouve pas la fermeture du serveur d'autorisation OAuth.

Si une variante est retenue, l'approbation doit identifier la personne, l'organisation, la machine, le client OAuth, la nature de l'action, ses paramètres et sa durée. Les contrôles doivent être appliqués côté serveur à chaque étape pertinente. La personne approuve depuis un poste qui n'est pas sous le contrôle de l'agent IA ; examiner #49 et l'isolement des clients OAuth.

Prévoir retrait d'un consentement, arrêt immédiat, expiration, changement de rôle et perte de connexion. Une décision produite par une IA ne tient jamais lieu de contrôle de sécurité déterministe.

## 7. Journaux et alertes

Conserver l'auteur réel et, le cas échéant, l'identité représentée. Les actions d'un administrateur agissant sous un autre compte ne doivent pas devenir indiscernables de celles de ce compte (#6). Vérifier que les refus, débuts, fins, erreurs et dégradations sont attribués et horodatés.

Les gardes SQL de tables en ajout seul limitent des opérations applicatives mais ne rendent pas les journaux inviolables face au propriétaire de la base ou de l'hôte. Un export hors du domaine d'administration du RMM doit être spécifié et testé si cette protection est recherchée.

Définir des seuils et alertes pour saturation de logs, reconnexions anormales, échecs de signature, changement de privilège, exécution de masse, pertes d'enregistrement et échec d'export. Masquer tokens, cookies, URL à capacité et secrets dans toutes les couches, y compris le proxy.

## 8. Maintenance et mise à jour

Suivre la [gestion de configuration](10-configuration-et-livraison.md) et la [politique de vulnérabilités](11-vulnerabilites-et-maintenance.md). Installer le serveur avant les agents, conformément au comportement de compatibilité documenté. Conserver une capacité de restauration contrôlée.

Un retour arrière fonctionnel destiné à réparer un binaire défaillant est distinct d'une autorisation permanente d'installer n'importe quelle ancienne version. La politique de versions admises et d'exceptions de récupération doit être définie avec l'éditeur. Aucun plancher de version de sécurité n'est actuellement garanti par le contrôleur des agents de bureau ; le retour volontaire à une version antérieure fait partie du comportement décrit dans l'ADR 0007. Ne pas annoncer un refus technique d'une ancienne version avant son implémentation et sa preuve.

Une nouvelle version n'hérite pas automatiquement d'un éventuel certificat. Afficher la version réellement installée et sa correspondance avec le périmètre évalué.

## 9. Réponse à incident

En cas de suspicion : conserver les preuves, limiter les accès, arrêter les campagnes non nécessaires, identifier les organisations concernées et ouvrir le canal privé prévu par SECURITY.md. Le responsable décide des coupures et de la reprise à partir des informations vérifiées.

Distinguer perte de disque et compromission de clé. Restaurer la même clé peut être adapté à une panne ; après exposition de la clé, la rotation et le réenrôlement doivent être envisagés. Le [dossier cryptographique](04-mecanismes-cryptographiques.md) recense les clés ; les exercices restent à effectuer.

## 10. Registre d'exploitation minimal

Pour chaque instance : version/digests, administrateurs habilités, réseaux autorisés, paramètres actifs, date du dernier contrôle de restauration, dernier audit des dépendances, décision de mise à jour, incidents et exceptions. Effectuer une revue périodique des accès et de la configuration ; sa périodicité doit être choisie et approuvée, pas présentée comme déjà contractuelle.

La validation de ce guide nécessite une recette par une personne qui n'a pas participé à sa rédaction. Les écarts alimentent une issue avec correction du produit ou du guide, puis répétition de l'étape concernée.
