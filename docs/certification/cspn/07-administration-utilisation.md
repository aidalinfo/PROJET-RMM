# Guide d'administration et d'utilisation sécurisées

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-ADMIN-001 |
| Révision / date | 0.2 — 25 décembre 2026 |
| État | Projet : matrice et règle d'enrôlement approuvées (§ 2.5), points « à compléter » ouverts, parcours à rejouer par un tiers sur les artefacts candidats (§ 11) |
| Base | Version 0.17.24, commit 442640e3, plus les correctifs de #72 (acteur réel au journal, aucune modification sous l'identité d'un membre sauf la révocation d'un client MCP, connexion récente pour les rôles et les invitations), à livrer dans la version suivante |
| Pilote proposé | Exploitation et responsable sécurité |

## 1. Responsabilités et limites

| Personne | Ce qu'elle fait | Ce qu'elle ne fait pas |
| --- | --- | --- |
| Exploitant | Accès SSH au serveur : installation, CLI, transfert de machine, sauvegarde, reprise | N'agit pas sous un compte nominatif : la CLI est tracée `system:cli`, avec un motif |
| Administrateur de l'instance | Comptes, création d'organisations, versions des agents, journal de l'instance | N'a **aucun droit** dans une organisation dont il n'est pas membre |
| Propriétaire (`owner`) | Tout dans son organisation, dont la facturation, la suppression et les autres propriétaires | N'agit pas hors de son organisation |
| Administrateur (`admin`) | Membres, machines, réglages, journaux | Ni facturation, ni suppression de l'organisation, ni action sur un propriétaire |
| Technicien (`technician`) | Interventions, scripts, paquets, enrôlement | Ni droits, ni réglages, ni journal d'audit |
| Lecteur (`viewer`) | Consultation du parc et des journaux d'événements hors *Security* | Aucune action |

Un poste distant, ses fichiers, son écran et ses réponses sont des entrées non fiables.

Contexte retenu pour la préparation, à confirmer par le responsable du périmètre : agent Windows x86_64 seul, auto-hébergement seul, fonctions IA exclues du profil évalué. Les fonctions exclues doivent être réellement désactivées et testées.

Dans tout le guide, **« à compléter »** marque une décision que ce document ne prend pas.

## 2. Droits applicatifs

### 2.1 Matrice des capacités (rmm-server)

20 capacités et 4 rôles, relevés dans [authz.rs](../../../crates/server-core/src/authz.rs). La colonne « Interrupteur » nomme la fonctionnalité d'organisation qui coupe la capacité (§ 2.3).

| Capacité | Permet | Owner | Admin | Technicien | Lecteur | Interrupteur |
| --- | --- | --- | --- | --- | --- | --- |
| `view_machines` | Parc, inventaire, groupes, exécutions et leurs sorties, déploiements, tâches planifiées, état des réglages | Oui | Oui | Oui | Oui | — |
| `read_event_logs` | Journaux d'événements hors *Security*, export compris | Oui | Oui | Oui | Oui | Journaux |
| `run_commands` | Commandes, lecture des scripts, tâches planifiées, demandes IA | Oui | Oui | Oui | Non | Scripts |
| `manage_scripts` | Bibliothèque de scripts | Oui | Oui | Oui | Non | Scripts |
| `open_terminal` | Terminal distant | Oui | Oui | Oui | Non | Terminal |
| `remote_control` | Bureau distant | Oui | Oui | Oui | Non | Prise en main |
| `transfer_files` | Parcourir, créer, supprimer, transférer | Oui | Oui | Oui | Non | Fichiers |
| `manage_packages` | Paquets, fenêtres de maintenance, déploiements | Oui | Oui | Oui | Non | Paquets |
| `install_patches` | Correctifs Windows | Oui | Oui | Oui | Non | Paquets |
| `manage_enrollment` | Jetons d'enrôlement et liens de téléchargement de l'agent | Oui | Oui | Oui | Non | — |
| `manage_machines` | Désactiver, réactiver, retirer, changer de groupe ; groupes et consentement ; campagnes de mise à jour des agents | Oui | Oui | Non | Non | — |
| `read_security_log` | Journal *Security* | Oui | Oui | Non | Non | Journaux |
| `view_audit` | Journal d'audit, enregistrements de terminal | Oui | Oui | Non | Non | — |
| `manage_ip_allowlist` | Liste d'IP, lecture comprise | Oui | Oui | Non | Non | — |
| `manage_members` | Membres (exercé par la console, § 2.2) | Oui | Oui | Non | Non | — |
| `manage_ai_access` | Accès des agents IA | Oui | Oui | Non | Non | — |
| `manage_terminal_recording` | Enregistrement du terminal | Oui | Oui | Non | Non | — |
| `manage_download_page` | Page publique de téléchargement | Oui | Oui | Non | Non | — |
| `manage_features` | Interrupteurs de l'organisation | Oui | Oui | Non | Non | — |
| `manage_billing` | Facturation | Oui | Non | Non | Non | — |

Réservés à l'administrateur de l'instance, quel que soit son rôle dans l'organisation : déposer et retirer une version d'agent, lire le journal et l'état de l'instance.

### 2.2 Matrice des actions de compte (console)

Relevée dans [access.ts](../../../apps/console/shared/access.ts), [auth.ts](../../../apps/console/server/lib/auth.ts) et [member-admin.ts](../../../apps/console/server/lib/member-admin.ts).

| Action | Owner | Admin | Technicien | Lecteur | Garde supplémentaire |
| --- | --- | --- | --- | --- | --- |
| Renommer l'organisation | Oui | Oui | Non | Non | Marqueur interne non modifiable |
| Supprimer l'organisation | Oui | Non | Non | Non | Refusé tant que le parc n'est pas vide |
| Inviter, annuler une invitation | Oui | Oui | Non | Non | Inviter un administrateur ou un propriétaire : connexion de moins de 15 minutes ; un propriétaire : propriétaire seul |
| Changer un rôle | Oui | Oui | Non | Non | Connexion de moins de 15 minutes ; nommer ou rétrograder un propriétaire : propriétaire seul |
| Retirer un membre | Oui | Oui | Non | Non | Connexion de moins de 15 minutes ; un propriétaire : propriétaire seul |
| Désactiver, réactiver, exiger un nouveau mot de passe | Oui | Oui | Non | Non | Connexion de moins de 15 minutes ; jamais sur soi-même ; un propriétaire : propriétaire seul |
| Réinitialiser le second facteur | Oui | Oui | Non | Non | Mêmes gardes ; refusé si le compte est partagé avec une autre organisation ou administrateur de l'instance |
| Déconnecter les sessions | Oui | Oui | Non | Non | Jamais sur soi-même ; un propriétaire : propriétaire seul ; même refus pour un compte partagé |
| Exiger le second facteur, envoyer un lien de mot de passe | Oui | Oui | Non | Non | Jamais sur soi-même ; un propriétaire : propriétaire seul. Liens : 3 envois au plus par 10 minutes, par administrateur et par personne visée |
| Facturation | Oui | Non | Non | Non | — |
| Créer une organisation, administrer les comptes de l'instance | Non | Non | Non | Non | Administrateur de l'instance seul |

« Connexion de moins de 15 minutes » : se reconnecter, ou saisir un code TOTP sur la session ouverte. Au-delà, le serveur refuse (`403 REAUTH_REQUIRED`) et l'écran propose de confirmer son identité.

Gardes communes : une requête n'agit que sur l'organisation **active** ; l'organisation garde toujours un propriétaire actif ; une organisation résiliée ou une appartenance désactivée ne s'ouvre plus.

**Sous l'identité d'un membre** : un administrateur de l'instance peut ouvrir la console comme un membre (par l'API ; aucun écran ne le propose). Il y consulte. Le serveur refuse toute modification (`403 IMPERSONATION_FORBIDDEN`), quel que soit le rôle du membre représenté : membres, rôles, invitations, réglages de l'organisation, facturation, profil, mot de passe et second facteur du membre. **Seule exception : retirer l'accès d'un client MCP (outil d'IA) connecté au compte du membre.** Ce retrait est inscrit au journal de l'instance (`mcp_client.revoke`) au nom de l'administrateur réel. Lire, changer d'organisation active, se connecter, se déconnecter et revenir à son compte restent possibles : ces gestes ne modifient que sa propre session. Aucun jeton d'API n'est délivré : aucune action sur une machine n'est possible. Pour agir, l'administrateur se fait donner un rôle dans l'organisation et utilise son propre compte.

### 2.3 Fonctions conditionnelles

- **Six interrupteurs par organisation**, tous activés par défaut : prise en main, terminal, scripts, fichiers, paquets, journaux d'événements ([ADR 0026](../../adr/0026-fonctionnalites-par-organisation.md)). Ils s'appliquent à tous les rôles, propriétaire compris. Le refus est `403 feature_disabled` ; un refus de rôle est `403 forbidden`.
- **Couper empêche de lancer, jamais d'arrêter** : annuler une exécution, un déploiement ou une demande IA reste permis au rôle qui en a la capacité.
- **Rien n'est annulé d'office** : un déploiement déjà créé se poursuit après la coupure. Une tâche planifiée saute ses passages tant que « Scripts » est coupé.
- **Liste d'IP** de l'organisation : contrôlée avant le rôle. **Accès IA** : coupé par défaut ; à laisser coupé dans le profil proposé.

### 2.4 Écarts entre la console et le serveur

Aucun droit accordé par un côté et refusé par l'autre n'a été trouvé. Points à connaître :

| Constat | Conséquence |
| --- | --- |
| Les écrans masquent les actions ; seul le serveur décide | Un bouton absent n'est pas une preuve de refus |
| L'état des réglages (fonctionnalités, accès IA, enregistrement) est lisible par tout membre | Voulu : chacun sait s'il est enregistré. Seule la liste d'IP est masquée au technicien et au lecteur |
| « Connexion de moins de 15 minutes » mesure la fraîcheur de la session, pas l'usage d'un second facteur | Ne pas présenter ce contrôle comme une preuve de second facteur (#68) |
| Les sorties d'exécution sont lisibles par le lecteur | Ne pas afficher de secret dans un script |

### 2.5 Règles approuvées

Décisions de l'humain responsable du projet, relayées par son agent local le 24 décembre 2026, sans validation directe de sa part dans l'outil de suivi. La trace écrite signée reste à joindre au dossier.

| Sujet | État actuel du produit | Règle approuvée |
| --- | --- | --- |
| Matrice § 2.1 et § 2.2 | Appliquée par le serveur | Les quatre rôles gardent leurs droits actuels |
| Enrôlement par le technicien | Permis ; jeton de 30 jours et 10 000 usages au plus | Autorisé, avec un jeton valable 7 jours au plus |

La durée de 7 jours est une règle d'organisation : le produit ne l'impose pas, la personne qui crée le jeton la choisit.

Simples conseils, sans valeur de règle : créer un jeton par intervention, limiter ses usages au nombre de postes, le révoquer à la fin et revoir de temps en temps les jetons actifs.

### 2.6 Preuves des refus

Les refus sont vérifiés par appel HTTP direct, sans passer par un écran :

| Couche | Essai | Ce qui est vérifié |
| --- | --- | --- |
| rmm-server | [roles.rs](../../../crates/server-api/tests/roles.rs) | Chaque route du contrat OpenAPI pour les 4 rôles ; une route ajoutée sans droit déclaré fait échouer l'essai ; refus audités |
| rmm-server | [fonctionnalites.rs](../../../crates/server-api/tests/fonctionnalites.rs) | Interrupteurs, fermeture des sessions, arrêt après coupure |
| Console | [matrice-roles.spec.ts](../../../apps/console/tests/integration/matrice-roles.spec.ts) | Actions du § 2.2 pour les 4 rôles : réponse, état relu en base, refus audité ; administration de l'instance refusée au propriétaire |
| Console | [impersonation.spec.ts](../../../apps/console/tests/integration/impersonation.spec.ts) | Sous l'identité d'un membre : chaque route de modification refusée, état inchangé en base, refus audité ; une seule exception, figée par l'essai ; lecture et retour permis |
| Console | [mcp-oauth.spec.ts](../../../apps/console/tests/integration/mcp-oauth.spec.ts) | Cette exception : client MCP réellement révoqué, administrateur réel au journal, réussite comme échec |
| Console | [member-admin.spec.ts](../../../apps/console/tests/integration/member-admin.spec.ts) | Effets et gardes de chaque action sur un membre |

Ces essais tournent sur un banc automatisé. Ils ne remplacent pas TEST-10 du [plan de recette](08-plan-evaluation-et-recette.md), à exécuter sur les artefacts candidats.

## 3. Comptes et authentification

Le mot de passe compte 12 caractères au moins. Le second facteur (TOTP) existe, mais le produit ne l'impose pas à un rôle : un administrateur l'exige membre par membre. La liste d'IP n'est pas un second facteur.

### 3.1 Arrivée

1. Faire valider le rôle et l'organisation par leur responsable ; noter la référence de la demande.
2. Utilisateurs › inviter, avec le rôle le plus faible qui convient. L'invitation vaut 7 jours.
3. Vérifier l'identité de la personne par un canal déjà connu. Elle choisit elle-même son mot de passe.
4. Action « Exiger la double authentification » sur le membre : tant qu'elle n'est pas activée, le compte ne peut rien faire d'autre.
5. La personne range ses codes de secours hors du poste. Contrôler dans la liste des membres que le facteur est actif.

### 3.2 Changement de droits

1. Changer le rôle dans Utilisateurs. Si la connexion date de plus de 15 minutes, la console demande de confirmer son identité.
2. Pour une baisse de droits, déconnecter aussi les sessions du membre.
3. Revoir ce que la personne a créé (§ 3.3, étape 3).
4. Contrôler l'entrée `member.role.update` au journal d'audit.

### 3.3 Départ

1. **Désactiver l'accès** du membre. Si le compte n'appartient qu'à cette organisation, ses sessions, ses appareils de confiance et ses accès OAuth sont coupés. S'il est partagé, seules ses sessions ouvertes sur cette organisation le sont.
2. Un jeton d'API déjà émis reste accepté 5 minutes, plus 10 secondes de tolérance. Une session ouverte (terminal, bureau, fichiers) s'arrête à son renouvellement, dans la même borne. rmm-server refuse tout jeton de plus de 5 minutes ([ADR 0040](../../adr/0040-rotation-et-revocation-des-cles-de-jetons.md)). **Cette borne est déduite du code, pas mesurée ; le délai à inscrire dans la cible est à compléter (#67).** En urgence, ne pas l'attendre : § 4.6.
3. Revoir ce qui survit à la personne : jetons d'enrôlement, liens de téléchargement, tâches planifiées, déploiements et exécutions en cours. **Une tâche planifiée continue après le départ de son auteur** : la reprendre, la suspendre ou la supprimer.
4. Changer les secrets que la personne connaissait (comptes de service, mots de passe inscrits dans des scripts).
5. Contrôler `member.disable` au journal, puis retirer le membre quand les vérifications sont closes.

Effets d'une révocation sur les sessions, les commandes en cours, les tâches planifiées et les actions IA déjà validées ; cas du serveur injoignable : état actuel et orientations retenues dans l'[ADR 0043](../../adr/0043-revocation-des-droits-en-cours.md). **Ces orientations ne sont pas encore dans le produit** : appliquer ce guide jusque-là (#67).

### 3.4 Second facteur perdu

| Situation | Ce qui existe aujourd'hui |
| --- | --- |
| La personne a un code de secours | Elle se connecte avec, puis régénère ses codes et enrôle un nouveau facteur |
| Membre d'une seule organisation | Un propriétaire ou un administrateur vérifie son identité, puis « Réinitialiser la double authentification » : facteur et codes supprimés, sessions coupées, nouvel enrôlement obligatoire. Un propriétaire ne peut être traité que par un autre propriétaire |
| Compte partagé entre organisations, ou administrateur de l'instance | Action refusée dans l'organisation. **Aucune opération dédiée n'existe au niveau de l'instance** : compte de remplacement (§ 3.5) |

Vérification d'identité exigée et personnes habilitées : **à compléter (#68)**.

### 3.5 Compte de secours

État du produit : pas de compte de secours intégré, ni de commande qui réinitialise un mot de passe ou un second facteur. L'exploitant peut créer un compte neuf depuis le serveur, sans passer par la console ni par la liste d'IP ([guide d'installation](../../exploitation/installation.md), CLI `console-admin`) :

- `admin create` : un nouvel administrateur de l'instance ;
- `org add-member --role owner` : un nouveau propriétaire dans une organisation qui n'en a plus de joignable ;
- `ip-allowlist list|add|remove|clear` : lever un verrouillage par liste d'IP.

Le mot de passe se donne par fichier protégé ou entrée standard, jamais en argument. Chaque commande est auditée avec un motif. Un accès SSH au serveur vaut donc un accès d'administration : le protéger au même niveau.

Après usage : enrôler un second facteur sur le compte créé, traiter l'ancien compte, retirer le compte de remplacement, noter l'incident.

**À compléter (#68)** : opérations qui redemandent un code, second facteur du lecteur, durée d'inactivité, les deux personnes du secours, lieu de conservation des accès et fréquence de l'exercice.

## 4. Opérations sur les machines

### 4.1 Avant toute action

1. Vérifier l'organisation active, puis le nom et l'identifiant du poste.
2. Noter la référence d'intervention et le résultat attendu.
3. Choisir l'outil le moins puissant, et le contexte utilisateur plutôt que système quand il suffit.

### 4.2 Avant une prise en main

1. Contrôler le mode de consentement du groupe : `prompt` (demande), `notify` (information) ou `none` (rien). Seuls propriétaire et administrateur le changent. Mode retenu et exceptions : **à compléter** ; recommandation : `prompt` pour les postes occupés, `none` seulement pour les machines sans utilisateur.
2. Prévenir la personne ; lui faire fermer ce qui ne concerne pas l'intervention.
3. Vérifier le bandeau d'enregistrement du terminal. **Le bureau et les fichiers ne sont pas enregistrés** : seules leur ouverture, leur fermeture et leurs opérations sont auditées.
4. Fermer la session à la fin. Par défaut, une session dure 8 heures au plus et se ferme après 1 heure sans saisie ; ces valeurs sont provisoires.

### 4.3 Avant une exécution de masse

Une exécution ou un déploiement vise 1 000 machines au plus. **Le produit ne demande pas de seconde validation.**

1. Script ou paquet d'origine connue ; version et paramètres notés ; aucun secret dans le texte ni dans la sortie.
2. Essai sur une machine, puis sur un petit groupe représentatif ; contrôler les résultats.
3. Préférer un déploiement avec fenêtre de maintenance et simultanéité réduite à une exécution immédiate.
4. Garder l'écran de l'exécution ouvert et savoir qui annule (§ 4.6).

### 4.4 Transfert d'une machine vers une autre organisation

Opération de l'exploitant, sur le serveur ; aucune route de l'API ne l'expose.

1. Accord des deux organisations.
2. Annuler les exécutions et déploiements qui visent la machine ; attendre la fin de ceux qui tournent.
3. Désactiver la machine dans l'organisation d'origine ; contrôler qu'elle est déconnectée.
4. Lancer `transfer-machine` ([guide du serveur](../../exploitation/serveur.md)). La commande refuse une machine active et une organisation cible résiliée. Les travaux encore en attente sont clos.
5. Contrôler `machine.transfer_out` et `machine.transfer_in` dans les deux journaux.
6. Vérifier le groupe d'arrivée et son consentement, puis réactiver.

L'inventaire suit la machine ; l'historique des exécutions reste à l'organisation d'origine.

### 4.5 Désactivation et retrait d'une machine

| | Désactiver | Retirer du parc |
| --- | --- | --- |
| Usage | Perte, vol, suspicion, transfert | Fin de vie |
| Connexion | Coupée, reconnexion refusée | Coupée, reconnexion refusée |
| Nouveaux ordres et téléchargements | Refusés | Refusés |
| Travaux en attente | **Conservés** : les annuler si la machine doit être réactivée | Clos |
| Données | Conservées | Inventaire effacé, historique conservé |
| Retour | Réactiver | Réenrôler l'agent : il devient une nouvelle machine |

La désactivation n'efface rien sur le poste et n'arrête pas de façon garantie un processus déjà lancé. Pour un poste volé, changer aussi les secrets qu'il contenait.

### 4.6 Arrêt d'urgence

Qui : propriétaire ou administrateur ; un technicien peut annuler une exécution ou un déploiement.

| À arrêter | Geste | Ce qu'il ne fait pas |
| --- | --- | --- |
| Terminal, bureau, fichiers | Couper l'interrupteur dans Paramètres › Politiques : les sessions de l'organisation se ferment aussitôt | N'annule aucune commande |
| Exécution | Annuler l'exécution | L'ordre part aux machines connectées seulement, et n'est pas renvoyé à une machine injoignable : la désactiver |
| Déploiement de paquet | Annuler le déploiement ; l'arrêt est redemandé aux agents injoignables | Un agent ancien ou un gestionnaire de paquets déjà lancé peut aller au bout |
| Correctifs Windows | Annuler : les machines en attente ne reçoivent rien | Une installation commencée va au bout |
| Tâches planifiées | Suspendre la tâche, annuler le passage en attente, **puis** couper « Scripts » si besoin | Une fois « Scripts » coupé, la tâche ne se modifie plus ; ses passages sont sautés |
| Une machine | La désactiver | Voir § 4.5 |
| Un compte | Désactiver l'accès, puis couper l'interrupteur concerné sans attendre l'expiration du jeton | Voir § 3.3 |
| Toute l'instance | Exploitant : arrêter le service `rmm-server` ; plus aucun ordre ne part | Sort des processus déjà lancés sur les postes : **à compléter (#67)** |

La résiliation d'une organisation (`org end-contract`) **n'est pas un arrêt d'urgence** : elle ferme l'accès des membres, mais les agents restent connectés et les tâches planifiées tournent.

Après l'arrêt : lire les résultats machine par machine, car « annulé » ne prouve pas que rien ne s'est exécuté.

## 5. Terminal, scripts, paquets et bureau distant

Ne lancer que des scripts et paquets dont l'origine, la version, les paramètres et le périmètre sont identifiés. Le journal doit permettre de retrouver les paramètres réellement exécutés, même si la bibliothèque est modifiée ensuite (#58).

### 5.1 Enregistrement du terminal

Activé par défaut, réglable par le propriétaire ou l'administrateur. **Tout ce qui est tapé est enregistré, mots de passe compris** : informer les techniciens et ne pas saisir de secret. Seuls propriétaire et administrateur relisent ; chaque lecture est auditée (`terminal.recording.read`).

### 5.2 État dégradé

L'enregistrement peut devenir incomplet. L'écran le marque comme tronqué, le journal porte `terminal.recording.degraded` avec sa cause, et `terminal.close` porte `recording_truncated`.

| Cause | Effet sur la session | Conduite |
| --- | --- | --- |
| `queue_full`, `database_error`, `create_failed` | Continue, enregistrement incomplet ou absent | Fermer la session, prévenir l'exploitant (base, disque), ne rouvrir qu'après correction |
| `output_limit` (20 Mio de sortie) | Continue ; les saisies restent enregistrées | Rouvrir une session si la trace complète est nécessaire |
| `input_limit` (4 Mio de saisie) | Session fermée | Utiliser un transfert de fichier plutôt qu'un collage |

Recommandation : contrôler ces événements chaque jour, et noter les gestes à la main tant que l'état dure. Si une session non enregistrée est inacceptable, couper l'interrupteur « Terminal » jusqu'au rétablissement : le produit ne bloque pas la session de lui-même.

## 6. Accès MCP/IA

Pour la première configuration proposée, les accès IA restent désactivés jusqu'à validation du périmètre. Une absence de menu ou une variable RMM_MCP_RESOURCE vide ne prouve pas la fermeture du serveur d'autorisation OAuth : elle se vérifie par TEST-26.

Si une variante est retenue, l'approbation doit identifier la personne, l'organisation, la machine, le client OAuth, la nature de l'action, ses paramètres et sa durée. Les contrôles doivent être appliqués côté serveur à chaque étape pertinente. La personne approuve depuis un poste qui n'est pas sous le contrôle de l'agent IA (#49).

Pour tout arrêter : couper « Accès des agents IA » dans Paramètres › Politiques ; les sessions IA de bureau se ferment. Une commande déjà validée s'annule comme une exécution (§ 4.6). Une décision produite par une IA ne tient jamais lieu de contrôle de sécurité déterministe.

## 7. Journaux et alertes

### 7.1 Consulter

| Trace | Qui | Où |
| --- | --- | --- |
| Audit de l'organisation, refus compris | Propriétaire, administrateur | Écran Audit ; `GET /api/v1/audit`, filtres par action, acteur, cible, résultat, dates et canal |
| Audit de l'instance (connexions, comptes) | Administrateur de l'instance | `GET /api/v1/instance/audit` |
| Enregistrements de terminal | Propriétaire, administrateur | Écran des enregistrements |
| Journaux d'événements d'un poste | Tous ; *Security* : propriétaire, administrateur | Fiche de la machine |

Une action faite par un administrateur de l'instance sous l'identité d'un membre porte l'administrateur réel comme acteur dans tous les journaux de la console, refus compris ; le membre représenté figure en détail (`impersonatedUserId`). Le début et la fin sont inscrits au journal de chaque organisation du membre (#6). Chaque modification refusée sous cette identité (§ 2.2) laisse une entrée `auth.impersonation.denied`, avec la route et l'action demandées.

**Entrées écrites par la version 0.17.24 ou une version antérieure** : pour une action sur le compte d'un membre ou la révocation d'un client MCP, l'acteur inscrit est le membre représenté et l'administrateur réel n'est que dans le détail `impersonatedBy` ; un refus opposé pendant une session d'agent IA n'y mentionne pas l'administrateur. Ces entrées ne sont pas réécrites. Une entrée qui porte `impersonatedBy` sans `impersonatedUserId` est de ce type : lire l'administrateur dans `impersonatedBy`.

### 7.2 Exporter

- **Journaux d'événements d'un poste** : export CSV ou JSON, audité.
- **Enregistrement de terminal** : une ligne JSON par événement, par l'API.
- **Journal d'audit : aucune fonction d'export.** Pour un dossier, relever les pages de l'API (200 entrées au plus par page) sur une période fermée, noter les filtres, la date et l'auteur du relevé, calculer une empreinte et ranger le tout hors du serveur. La sauvegarde de la base contient aussi le journal.

Conservation par défaut : 365 jours pour l'audit et les enregistrements ([conservation](../../exploitation/conservation.md)). Relever ce qui doit durer davantage avant l'échéance.

### 7.3 Limites et alertes

Les tables d'audit refusent la modification, mais cela ne les rend pas inviolables face au propriétaire de la base ou de l'hôte. Un export continu hors du domaine d'administration du RMM reste à spécifier si cette protection est recherchée.

Définir des seuils et alertes pour saturation de logs, reconnexions anormales, échecs de signature, changement de privilège, exécution de masse, pertes d'enregistrement et échec d'export. Masquer tokens, cookies, URL à capacité et secrets dans toutes les couches, y compris le proxy.

### 7.4 Limites ouvertes et mesures temporaires

État relevé le 23 décembre 2026. Les huit issues ci-dessous sont **fermées, avec le label « à recetter »** : la correction est dans le code, la recette sur les artefacts candidats n'est pas faite.

| Issue | Dans le code | Reste ouvert | Mesure applicable maintenant |
| --- | --- | --- | --- |
| #2 Transfert de machine | Travaux en attente clos, machine désactivée exigée | Recette avec un travail en cours | Suivre l'ordre du § 4.4 : annuler et attendre avant de transférer |
| #6 Action sous une autre identité | Acteur réel dans tous les journaux de la console, toute modification refusée sauf la révocation d'un client MCP, pas de jeton d'API | Recette de bout en bout ; choix par organisation (#68) | Réserver cette fonction au support, avec référence d'intervention ; pour les anciennes entrées, § 7.1 |
| #17 Désactivation pendant une connexion | État relu après l'inscription de l'agent | Recette sur poste réel | Contrôler que la machine reste hors ligne après désactivation |
| #18 Téléchargements d'une machine désactivée | Refusés | Recette sur poste réel | Désactiver plutôt que seulement déconnecter |
| #49 Indépendance de l'approbation humaine (IA) | Console gelée pendant une session IA de bureau | Recette avec une session réelle | Garder les fonctions IA coupées ; sinon, approuver depuis un autre poste |
| #51 Taille des enregistrements | Plafonds par session, relecture en flux | Mesure de la taille cumulée en recette | Surveiller l'espace disque de la base |
| #55 Trace des troncatures | Événement d'audit et marque visible | La session continue sans trace complète | § 5.2 |
| #57 Arrêt après coupure d'une fonctionnalité | Annulation permise au rôle seul | Recette avec un travail en cours | Annuler les travaux avant de couper (§ 4.6) |

Issues ouvertes qui bornent ce guide : **#67** (révocation) et **#68** (second facteur, secours).

## 8. Maintenance et mise à jour

Suivre la [gestion de configuration](10-configuration-et-livraison.md) et la [politique de vulnérabilités](11-vulnerabilites-et-maintenance.md). Installer le serveur avant les agents, conformément au comportement de compatibilité documenté. Conserver une capacité de restauration contrôlée.

Un retour arrière fonctionnel destiné à réparer un binaire défaillant est distinct d'une autorisation permanente d'installer n'importe quelle ancienne version. La politique de versions admises et d'exceptions de récupération doit être définie avec l'éditeur. Aucun plancher de version de sécurité n'est actuellement garanti par le contrôleur des agents de bureau ; le retour volontaire à une version antérieure fait partie du comportement décrit dans l'ADR 0007. Ne pas annoncer un refus technique d'une ancienne version avant son implémentation et sa preuve.

Une nouvelle version n'hérite pas automatiquement d'un éventuel certificat. Afficher la version réellement installée et sa correspondance avec le périmètre évalué.

## 9. Réponse à incident

En cas de suspicion : conserver les preuves, limiter les accès, arrêter les campagnes non nécessaires, identifier les organisations concernées et ouvrir le canal privé prévu par SECURITY.md. Le responsable décide des coupures et de la reprise à partir des informations vérifiées.

Distinguer perte de disque et compromission de clé ([`sauvegarde.md` § 7](../../exploitation/sauvegarde.md)). Après une panne, restaurer la même identité : les agents reviennent seuls. Après exposition d'une clé du serveur, ne pas la restaurer : nouvelle identité et réinstallation de chaque agent ; un poste pas encore réinstallé fait toujours confiance à la clé exposée. Toute restauration ramène les membres, machines et jetons retirés ou révoqués depuis la sauvegarde : les retirer de nouveau avant de basculer le DNS. Clé de signature des jetons ou `BETTER_AUTH_SECRET` : suivre la [procédure de révocation d'urgence](../../exploitation/cles-de-jetons.md) ; changer ce secret impose à chacun de réenrôler son second facteur. Le [dossier cryptographique](04-mecanismes-cryptographiques.md) recense les clés ; les exercices restent à effectuer.

## 10. Registre d'exploitation minimal

Pour chaque instance : version/digests, administrateurs habilités, réseaux autorisés, paramètres actifs, date du dernier contrôle de restauration, dernier audit des dépendances, décision de mise à jour, incidents et exceptions. Y noter aussi, **datés et hors du serveur**, chaque retrait de membre, désactivation de machine, révocation de jeton et révocation de clé : c'est la seule source pour les refaire après une restauration. Effectuer une revue périodique des accès et de la configuration ; sa périodicité doit être choisie et approuvée, pas présentée comme déjà contractuelle.

## 11. Relecture par une personne extérieure

**Non faite.** Elle relève de TEST-45 et exige une personne qui n'a participé ni au code ni à ce guide. Elle reçoit ce guide, une instance candidate avec des données fictives et un compte par rôle, sans explication orale ni accès au code.

| Parcours | À faire avec le seul guide | Attendu |
| --- | --- | --- |
| Administrateur | Inviter un technicien, exiger son second facteur, baisser son rôle, le désactiver ; couper le terminal pendant une session ; retrouver ces gestes au journal | § 3.1 à § 3.3, § 4.6, § 7.1 |
| Technicien | Créer puis révoquer un jeton d'enrôlement, prendre la main avec consentement, lancer puis annuler une exécution ; tenter d'inviter un membre et d'ouvrir le journal d'audit | § 4.1 à § 4.3 ; les deux tentatives sont refusées |
| Lecteur | Consulter une machine et ses journaux ; tenter une commande et le journal *Security* | § 2.1 ; les deux tentatives sont refusées |
| Exploitant | Lever un verrouillage par liste d'IP, créer un compte de remplacement, transférer une machine | § 3.5, § 4.4 |

À consigner : version et digests, nom et fonction du relecteur, date, étape bloquante, texte mal compris, écart constaté. Chaque écart alimente une issue avec correction du produit ou du guide, puis l'étape est rejouée. La clôture revient au mainteneur et au responsable sécurité.
