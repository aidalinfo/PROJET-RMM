# Brancher un agent IA sur le parc (serveur MCP)

Le RMM sert un **serveur MCP** : un agent IA (Claude Code, claude.ai, ChatGPT, tout client MCP) peut lire
le parc des organisations où vous l'avez autorisé — machines, inventaire, logiciels, correctifs Windows,
journaux d'événements, scripts, exécutions, déploiements, audit — et, si l'organisation l'autorise,
**proposer** l'exécution d'un script, que vous **validez vous-même dans la console** (section 5). Aucun
outil n'agit sans cette validation. Décision et sécurité : ADR 0018 (`docs/adr/0018-serveur-mcp.md`) et
ADR 0022 (`docs/adr/0022-actions-des-agents-ia.md`).

## 1. Allumer le serveur MCP (exploitant)

Le serveur MCP est **coupé par défaut**. Pour l'allumer, dans `deploy/compose/.env` :

```sh
RMM_MCP_RESOURCE=https://console.<domaine>/mcp
```

puis `docker compose up -d`. Cette seule variable sert `/mcp` (rmm-server) **et** exempte de la liste
d'IP de l'instance `/mcp` et les points OAuth appelés par les serveurs des clients MCP (Caddy :
`RMM_MCP_PUBLIC_PATHS`, posée par le compose à partir de `RMM_MCP_RESOURCE`). Pour couper le MCP :
retirer la ligne (ou `RMM_MCP_RESOURCE=`), puis `docker compose up -d` ; plus aucun de ces chemins
n'échappe alors à la liste d'IP, et la console ne sert plus le serveur d'autorisation OAuth (404 sur
l'inscription de clients, l'autorisation, les jetons et la découverte). Hors compose, poser ou vider vous-même `RMM_MCP_PUBLIC_PATHS` pour
Caddy en même temps que `RMM_MCP_RESOURCE` pour rmm-server.

## 2. Ouvrir l'organisation aux agents IA

Désactivé par défaut. Un **owner** ou un **admin** l'active dans Paramètres › Politiques de sécurité
(carte « Accès des agents IA », capacité `manage_ai_access` ; les autres membres voient l'état sans pouvoir
le changer) ; le changement est inscrit au journal d'audit (`ai_access.update`). Désactivé,
l'organisation n'est plus lisible par aucun agent dès l'appel suivant.

La liste d'IP de l'organisation **ne s'applique pas** à la lecture ni aux propositions d'exécution des
agents IA (`/mcp`) : claude.ai et ChatGPT appellent depuis les serveurs de leur éditeur. Elle
**s'applique au dépannage visuel** (outils `desktop_*`, § 5 bis). L'exploitant peut restreindre tout
`/mcp` à des plages connues (`RMM_MCP_ALLOWED_CIDRS`).

Elle s'applique en revanche à l'**autorisation** : l'écran de consentement, `authorize` et le consentement
sont refusés (403 `IP_NOT_ALLOWED`, audité `mcp_client.ip_denied` au journal de l'organisation) si l'adresse
de la personne n'est pas admise par la liste de **chacune** des organisations que l'agent pourra lire, et
pas seulement par celle de l'organisation active (issue #150). Une liste illisible donne 503.

## 3. Brancher le client

Adresse du serveur : `https://console.<domaine>/mcp`.

- **Claude Code** : `claude mcp add --transport http rmm https://console.<domaine>/mcp`, puis `/mcp` dans
  Claude Code pour se connecter.
- **claude.ai** : Réglages → Connecteurs → Ajouter un connecteur personnalisé, avec la même adresse.

Le client ouvre la page de connexion de la console (double authentification comprise) puis l'**écran de
consentement** (`/consent`) : nom de l'application, hôte qui recevra l'accès, ce que l'agent pourra faire et
la liste des organisations qu'il pourra lire (celles où vous êtes membre et dont l'accès des agents IA est
activé). « Refuser » renvoie `access_denied` au client. L'agent lit avec **vos** droits (un `viewer` ne lit
ni les scripts ni l'audit). Une demande de connexion expire au bout de quelques minutes : la page de
connexion le dit et propose de se connecter sans elle.

### Révoquer

Paramètres › **Agents IA** (`/settings/ai-agents`) : adresse du serveur, commande Claude Code, mode d'emploi
claude.ai et **Mes connexions**. « Révoquer » supprime votre consentement, vos jetons de rafraîchissement
et les codes d'autorisation en attente pour cette application (`mcp_client.revoke` au journal de
l'instance) ; le prochain branchement repasse par l'écran de consentement. Un jeton d'accès déjà émis
reste valable au plus 5 minutes.

Sont aussi coupés, pour toutes les applications de la personne (jetons, pas les consentements) : mot de
passe réinitialisé, changé avec « Déconnecter mes autres sessions », mot de passe posé par un
administrateur, compte banni, une ou plusieurs sessions fermées (par la personne ou par un
administrateur), compte supprimé par un administrateur. Un compte banni n'obtient plus aucun jeton. Se
déconnecter de la console (« Se déconnecter ») ne coupe **pas** les applications branchées : les retirer
dans « Mes connexions ». Une application ne peut pas être autorisée pendant qu'un administrateur agit sous
l'identité d'un membre.

### Jetons

| Jeton | Durée | Forme |
|---|---|---|
| Accès | 5 minutes | JWT EdDSA signé par la console (`/api/auth/jwks`), `iss` = `RMM_JWT_ISSUER`, `aud` contient `RMM_MCP_RESOURCE`, `azp` = `client_id` = client OAuth (**obligatoire** : sans lui, ou si les deux diffèrent, `401`), `orgs` = organisations lisibles |
| Rafraîchissement | 14 jours glissants | opaque ; chaque rafraîchissement en émet un neuf et relit `orgs` ; inutilisé 14 jours, l'agent repasse par l'écran de consentement |

### Inscription des clients et débits

L'inscription dynamique est publique mais bornée : URL de retour en boucle locale (`http://127.0.0.1`,
`localhost`, `[::1]`) ou d'une origine de `RMM_MCP_REDIRECT_ORIGINS` ; `jwks_uri` et
`backchannel_logout_uri` refusés ; les routes de gestion des clients du fournisseur répondent 404.
Débits par adresse (claude.ai et ChatGPT appellent depuis quelques adresses partagées) : `token` 600 par
minute, `register` 30 par minute, `revoke` 120 par minute, `authorize` 30 par minute.

## 4. Ce que voit l'agent

- Le skill `rmm` (`skill://rmm/SKILL.md`, ou l'outil `skill_read`) : mode d'emploi des outils.
- `orgs_list`, puis chaque outil avec `org` (facultatif si une seule organisation est lisible).
- Outils : `machines_list`, `machine_get`, `machine_inventory`, `machine_software`, `software_search`,
  `machine_windows_updates`, `machine_event_log`, `groups_list`, `scripts_list`, `script_get`,
  `executions_list`, `execution_get`, `execution_results`, `deployments_list`, `deployment_get`,
  `deployment_targets`, `maintenance_windows_list`, `packages_list`, `audit_list` ; et les outils
  d'action de la section 5.
- Refus rendus comme résultats d'outil : `ai_access_disabled`, `org_required`, `org_not_allowed`,
  `forbidden`, `not_found`, `invalid`, `machine_offline`, `rate_limited` (120 appels d'outil par minute et
  par personne au plus).
- Les journaux *Security* et *ForwardedEvents* ne sont jamais lisibles par un agent IA.

## 5. Actions : l'agent propose, vous validez

**Réglage.** Désactivé par défaut. Dans Paramètres › Politiques de sécurité, carte « Accès des agents
IA », un owner ou un admin coche « Autoriser les agents à proposer des actions (validées par un
humain) » ; il exige l'accès en lecture, et couper la lecture coupe les actions. Le réglage est relu à
chaque appel et à chaque validation : le couper rend aussitôt les demandes en attente non validables.

**Portée.** Le client doit avoir reçu la portée `rmm:actions` à l'écran de consentement (ligne
« Proposer des actions sur les machines (chaque action sera validée par vous dans la console) »). Un
client connecté avant cette version doit être reconnecté (Paramètres › Agents IA › Révoquer, puis
rebrancher).

**Déroulé.**

1. L'agent appelle `execution_propose` : machines (50 au plus) ou groupe, script de la bibliothèque ou
   script en clair (64 Kio au plus) avec son shell, contexte (`system` ou `logged_on_user`), délai et
   justification, et `parameters` (nom → valeur) : les paramètres du script, passés en variables
   d'environnement (ADR 0029) — pour un script de la bibliothèque, ses paramètres déclarés seulement,
   défaut pris pour un absent. Jamais de valeur secrète : un script qui déclare un paramètre secret se
   lance depuis la console. Rien ne part vers les postes ; la demande est en attente 15 minutes au plus,
   10 au plus par personne et par organisation.
2. Il vous donne le lien `https://console.<domaine>/ai-actions/<id>?org=<organisation>` (la console
   bascule sur cette organisation). L'écran montre l'application cliente, la justification **écrite par
   l'agent**, les machines et leur état, le shell, le **contexte d'exécution**, le délai et le **texte
   intégral** du script, numéroté, avec son empreinte SHA-256. Menu « Actions des agents IA » : vos
   demandes en attente, puis l'historique.
3. **Vous seul** (la personne pour qui l'agent agit), avec le droit d'exécuter des commandes et une
   **connexion de moins de 15 minutes** (sinon, avec la double authentification active, la console
   demande le code de votre application d'authentification ; sans elle, « Se reconnecter pour
   valider »), validez ou refusez
   (motif facultatif, rendu à l'agent). Ce qui s'exécute est exactement ce qui est affiché, même si le
   script de la bibliothèque a changé depuis. Une machine retirée entre-temps ou le réglage coupé :
   la demande est refusée, rien n'est exécuté.
4. L'agent suit la demande (`action_get`), puis lit le résultat (`execution_get`,
   `execution_results`). L'exécution affiche « Proposée par <application> (agent IA), validée par
   <personne> ».

Outils d'action : `execution_propose`, `action_get`, `actions_list`, `action_cancel` (retire une demande
en attente), `execution_cancel` (interrompt une exécution issue d'une de vos demandes validées). Refus
propres : `ai_actions_disabled`, `insufficient_scope`, `too_many_pending` (10 demandes en attente),
`too_many_requests` (30 propositions par heure et par personne, retirées comprises), `forbidden`,
`not_found`.

Une demande appartient à la personne **et au client OAuth** (l'application) qui l'a proposée : un autre
client de la même personne ne la lit, ne la liste, ne la retire ni n'en pilote la session de dépannage
(`not_found`, ou `forbidden` pour `execution_cancel`). Chaque refus est inscrit au journal
(`mcp.denied`, motif `foreign_ai_action_request`, client demandeur et client appelant). La console n'est
pas concernée : la personne valide, refuse et arrête quelle que soit l'application (ADR 0022, issue #66).

## 5 bis. Dépannage visuel : l'agent voit l'écran, clique et tape

**Réglage.** Troisième interrupteur de la carte « Accès des agents IA » : « Dépannage visuel : voir
l'écran et utiliser la souris et le clavier », désactivé par défaut, grisé tant que les actions sont
coupées. Le couper ferme aussitôt les sessions ouvertes de l'organisation. Même portée `rmm:actions`.

**Liste d'IP.** Si l'organisation a une liste d'IP (Paramètres › Politiques de sécurité), l'adresse du
client IA doit y être admise pour demander une session **et** pour chaque capture ou action. La liste est
relue à chaque appel : une modification vaut dès l'action suivante. Une liste dont toutes les entrées ont
expiré refuse tout ; sans aucune entrée, rien ne change. Refus : `ip_not_allowed`, message en français
(`message`) et en anglais (`message_en`), inscrit au journal (`operator_ip.denied`, avec l'adresse et
l'outil). Terminer la session (`desktop_session_end`) reste possible depuis toute adresse.

claude.ai et ChatGPT appellent depuis les serveurs de leur éditeur, pas depuis votre poste. Avec une
liste d'IP, deux possibilités :

- ajouter à la liste les plages publiées par l'éditeur (elles valent alors aussi pour la console de
  l'organisation) ;
- utiliser un client IA installé sur un poste autorisé (Claude Code, par exemple).

**Déroulé.**

1. L'agent appelle `desktop_session_propose` : une machine, une durée de 5 à 30 minutes (15 par
   défaut), une justification. Rien n'est visible avant la validation.
2. Vous ouvrez le lien : l'écran dit « l'agent verra l'écran de <machine> et pourra utiliser la souris
   et le clavier pendant <durée> ». **Valider et ouvrir la session** exige, en plus des règles du §5, le
   droit de prise en main à distance ; l'appareil doit être en ligne et sans session de bureau ouverte
   (sinon la demande reste en attente, 409). Une session d'agent IA par machine, trois par personne.
3. Le consentement du poste suit le mode du groupe (`prompt`, `notify`, `none`) : la demande de prise
   en main est affichée au nom de « Agent IA / AI agent (<votre adresse>) ». Un refus ferme la
   session.
4. L'agent prend des captures (`desktop_screenshot` : PNG de 1 568 px de grand côté au plus) et agit
   (`desktop_click`, `desktop_move`, `desktop_scroll`, `desktop_type`, `desktop_key`,
   `desktop_select_screen`) ; chaque action rend une capture prise ~500 ms après. Ni Ctrl+Alt+Suppr ni
   presse-papiers. `desktop_type` tape touche par touche : la disposition du clavier du poste décide
   des caractères (`layout` `us` ou `fr`).
5. Sur la page de la demande, la visionneuse rejoint la **même** session : vous voyez ce que fait
   l'agent. **Arrêter la session de l'agent** (page ou liste) la coupe. Elle se ferme aussi à
   l'échéance ou par `desktop_session_end`.
6. **Pendant la session, votre console ne modifie rien** (ADR 0022, compléments des 7 et 8 décembre
   2026), dans toutes vos organisations. Le poste piloté peut être celui où votre console est
   ouverte : l'agent ne doit pas pouvoir y valider ses propres demandes ni s'y donner des accès qui
   survivraient à la session.
   - **Parc** (`409 ai_session_open`) : validation d'une demande d'agent IA, exécution, script, tâche
     planifiée, paquet, déploiement, terminal, fichiers, prise en main d'un autre appareil, réglages.
     À l'ouverture de la session, vos terminaux et vos vues d'autres appareils déjà ouverts sont
     fermés ; seule reste la vue de l'appareil que tient l'agent.
   - **Compte et organisation** (`409 AI_SESSION_OPEN`) : invitation, retrait ou changement de rôle
     d'un membre, réglages et suppression de l'organisation, profil, mot de passe, double
     authentification (y compris la reconfirmation par un code), autorisation d'un client MCP,
     administration de l'instance (comptes, rôles, usurpation). Si la console ne peut pas vérifier
     l'état des sessions, elle refuse aussi, par prudence (`503 AI_SESSION_STATE_UNAVAILABLE`).
   - **Restent permis** : lire, refuser une demande, regarder la session et l'arrêter, annuler une
     exécution, un déploiement ou une campagne ; vous connecter et vous déconnecter, fermer vos
     sessions, changer d'organisation active, refuser une invitation, révoquer un client MCP dans
     « Mes connexions ».

   Chaque refus de la console est inscrit au journal d'audit de l'organisation où vous agissiez
   (`auth.ai_session.denied`, pour le parc comme pour le compte et l'organisation). Arrêtez la
   session, puis agissez.

Le serveur décode lui-même le flux du poste (H.264 par OpenH264, ou tuiles JPEG) : aucune mise à jour
des agents des postes. L'image n'est jamais conservée, seulement son empreinte.

Outils : `desktop_session_propose`, `desktop_screenshot`, `desktop_click`, `desktop_move`,
`desktop_scroll`, `desktop_type`, `desktop_key`, `desktop_select_screen`, `desktop_session_end`. Refus
propres : `ai_desktop_disabled`, `ip_not_allowed`, `desktop_busy`, `too_many_sessions`, `session_not_open`,
`session_closed`, `session_expired`, `screenshot_required`, `screen_changed`, `no_image`,
`untypable`. Route de la console : `POST /api/v1/ai-actions/{id}/stop`. L'agent IA ne rejoint jamais
une session de bureau existante : si une s'ouvre pendant la validation, la demande est refusée
(`desktop_in_use`, motif dans `decision_note`).

## 6. Traçabilité (journalisation)

Tout ce que fait un agent IA est inscrit au journal d'audit de l'organisation avec `via: "mcp"` et
l'identifiant du client OAuth ; la page Audit le filtre (« Agents IA ») :

| Événement | Quand |
|---|---|
| `mcp.tool_call` | chaque appel d'outil dans une organisation, lecture comprise : outil, statut, durée, identifiants visés (appel réussi seulement), jamais les arguments libres ni les résultats |
| `mcp.denied`, `authz.denied` | refus (accès ou actions désactivés, rôle) |
| `operator_ip.denied` | outil du dépannage visuel appelé depuis une adresse que la liste d'IP de l'organisation n'admet pas (outil, adresse) |
| `ai_action.proposed` | proposition : script intégral, justification, machines, empreinte |
| `ai_action.approved` / `refused` / `expired` / `cancelled` | décision ou fin d'une demande |
| `command.run` / `command.cancel` | exécution et interruption, avec `ai_action_request_id` ; `command.run` porte le texte intégral du script pour **toutes** les exécutions, console comprise |
| `ai_access.update` | réglage changé (ancien et nouveau `enabled`, `actions_enabled`, `desktop_enabled`) |
| `desktop.ai_session.open` / `close` / `stop` | session de dépannage : ouverture (machine, durée, consentement), fin (motif, durée, nombre d'actions), arrêt depuis la console |
| `desktop.ai_input` | chaque action de l'agent, écrite **avant** l'envoi au poste (journal indisponible : rien n'est envoyé) : action, coordonnées (capture et image), touche, **texte tapé intégral**, empreinte de la capture de référence ; un envoi interrompu en cours de séquence ajoute une entrée en échec avec le nombre d'entrées remises (`controls_sent`) |
| `desktop.ai_screenshot` | chaque capture remise à l'agent : écran, dimensions, empreinte SHA-256 (jamais l'image) |
| `ai_action.refused` (`interrupted`) | validation interrompue par un arrêt brutal du serveur, reprise par le planificateur au bout de 2 minutes |

Les appels sans organisation (`orgs_list`, `skill_read`, refus `org_required`, `org_not_allowed`,
`rate_limited`) restent dans le journal du serveur, qui garde une ligne par appel (outil, utilisateur,
organisation, client, statut, durée).

## 7. Exploitation

| Variable | Défaut | Rôle |
|---|---|---|
| `RMM_MCP_RESOURCE` | vide : MCP coupé | URL publique du serveur, audience des jetons ; interrupteur unique dans le compose |
| `RMM_MCP_ISSUER` | `RMM_JWT_ISSUER` | émetteur attendu des jetons d'accès OAuth |
| `RMM_MCP_ALLOWED_CIDRS` | vide (toute IP) | plages admises sur `/mcp` |
| `RMM_MCP_ALLOWED_HOSTS` | hôte de `RMM_MCP_RESOURCE` | en-têtes `Host` admis |
| `RMM_MCP_PUBLIC_PATHS` (Caddy) | posée par le compose si `RMM_MCP_RESOURCE` l'est ; sinon vide | chemins exemptés de la liste d'IP de l'instance |
| `RMM_MCP_RESOURCE` (console) | vide | posée : la console exempte de ses listes d'IP les mêmes points OAuth que Caddy |
| `RMM_MCP_REDIRECT_ORIGINS` (console) | `https://claude.ai,https://claude.com,https://chatgpt.com` | origines admises des URL de retour des clients OAuth |

Caddy route `/mcp` vers l'écouteur opérateur et l'exempte de la liste d'IP de l'instance, avec les seuls
points OAuth appelés par les serveurs des clients (`deploy/compose/caddy/Caddyfile`).
