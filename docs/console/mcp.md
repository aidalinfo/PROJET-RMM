# Brancher un agent IA sur le parc (serveur MCP)

Le RMM sert un **serveur MCP** en lecture seule : un agent IA (Claude Code, claude.ai, ChatGPT, tout client
MCP) peut lire le parc des organisations où vous l'avez autorisé — machines, inventaire, logiciels,
correctifs Windows, journaux d'événements, scripts, exécutions, déploiements, audit. Il ne peut **rien
modifier**. Décision et sécurité : ADR 0018 (`docs/adr/0018-serveur-mcp.md`).

## 1. Allumer le serveur MCP (exploitant)

Le serveur MCP est **coupé par défaut**. Pour l'allumer, dans `deploy/compose/.env` :

```sh
RMM_MCP_RESOURCE=https://console.<domaine>/mcp
```

puis `docker compose up -d`. Cette seule variable sert `/mcp` (rmm-server) **et** exempte de la liste
d'IP de l'instance `/mcp` et les points OAuth appelés par les serveurs des clients MCP (Caddy :
`RMM_MCP_PUBLIC_PATHS`, posée par le compose à partir de `RMM_MCP_RESOURCE`). Pour couper le MCP :
retirer la ligne (ou `RMM_MCP_RESOURCE=`), puis `docker compose up -d` ; plus aucun de ces chemins
n'échappe alors à la liste d'IP. Hors compose, poser ou vider vous-même `RMM_MCP_PUBLIC_PATHS` pour
Caddy en même temps que `RMM_MCP_RESOURCE` pour rmm-server.

## 2. Ouvrir l'organisation aux agents IA

Désactivé par défaut. Un **owner** ou un **admin** l'active dans les réglages de l'organisation
(« Accès des agents IA ») ; le changement est inscrit au journal d'audit (`ai_access.update`). Désactivé,
l'organisation n'est plus lisible par aucun agent dès l'appel suivant.

La liste d'IP de l'organisation **ne s'applique pas** aux agents IA : claude.ai et ChatGPT appellent depuis
les serveurs de leur éditeur. L'exploitant peut restreindre `/mcp` à des plages connues
(`RMM_MCP_ALLOWED_CIDRS`).

## 3. Brancher le client

Adresse du serveur : `https://console.<domaine>/mcp`.

- **Claude Code** : `claude mcp add --transport http rmm https://console.<domaine>/mcp`, puis `/mcp` dans
  Claude Code pour se connecter.
- **claude.ai** : Réglages → Connecteurs → Ajouter un connecteur personnalisé, avec la même adresse.

Le client ouvre la page de connexion de la console puis l'écran de consentement : il ne lit que les
organisations ouvertes aux agents IA, avec **vos** droits (un `viewer` ne lit ni les scripts ni l'audit).
Les connexions autorisées se révoquent depuis l'écran « Agents IA » de votre compte.

## 4. Ce que voit l'agent

- Le skill `rmm` (`skill://rmm/SKILL.md`, ou l'outil `skill_read`) : mode d'emploi des outils.
- `orgs_list`, puis chaque outil avec `org` (facultatif si une seule organisation est lisible).
- Outils : `machines_list`, `machine_get`, `machine_inventory`, `machine_software`, `software_search`,
  `machine_windows_updates`, `machine_event_log`, `groups_list`, `scripts_list`, `script_get`,
  `executions_list`, `execution_get`, `execution_results`, `deployments_list`, `deployment_get`,
  `deployment_targets`, `maintenance_windows_list`, `packages_list`, `audit_list`.
- Refus rendus comme résultats d'outil : `ai_access_disabled`, `org_required`, `org_not_allowed`,
  `forbidden`, `not_found`, `invalid`, `machine_offline`, `rate_limited` (120 appels d'outil par minute et
  par personne au plus).
- Les journaux *Security* et *ForwardedEvents* ne sont jamais lisibles par un agent IA.

## 5. Traçabilité

Chaque refus (et chaque lecture du journal *Security*) fait par un agent IA est inscrit au journal d'audit
de l'organisation avec `via: "mcp"` et l'identifiant du client OAuth. Le serveur journalise chaque appel
(outil, utilisateur, organisation, client, statut, durée), jamais les arguments ni les résultats.

## 6. Exploitation

| Variable | Défaut | Rôle |
|---|---|---|
| `RMM_MCP_RESOURCE` | vide : MCP coupé | URL publique du serveur, audience des jetons ; interrupteur unique dans le compose |
| `RMM_MCP_ISSUER` | `RMM_JWT_ISSUER` | émetteur attendu des jetons d'accès OAuth |
| `RMM_MCP_ALLOWED_CIDRS` | vide (toute IP) | plages admises sur `/mcp` |
| `RMM_MCP_ALLOWED_HOSTS` | hôte de `RMM_MCP_RESOURCE` | en-têtes `Host` admis |
| `RMM_MCP_PUBLIC_PATHS` (Caddy) | posée par le compose si `RMM_MCP_RESOURCE` l'est ; sinon vide | chemins exemptés de la liste d'IP de l'instance |
| `RMM_MCP_REDIRECT_ORIGINS` (console) | `https://claude.ai,https://claude.com,https://chatgpt.com` | origines admises des URL de retour des clients OAuth |

Caddy route `/mcp` vers l'écouteur opérateur et l'exempte de la liste d'IP de l'instance, avec les seuls
points OAuth appelés par les serveurs des clients (`deploy/compose/caddy/Caddyfile`).
