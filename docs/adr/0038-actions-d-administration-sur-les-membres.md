# ADR 0038 — Actions d'administration sur les membres d'une organisation

- **Statut :** proposée (issue #315), à accepter à la relecture de la PR. Le choix du périmètre (§ 3) et la
  règle de la preuve d'identité (§ 5) ont été tranchés par la session qui a traité l'issue, selon les options
  recommandées. **Cette session a été ouverte par un agent : son choix ne vaut pas accord du commanditaire.**
- **Date :** 21 décembre 2026
- **Issue :** #315. Liens : #67 (révocation, CS-02), #68 (second facteur des actions sensibles, CS-03), #125
  (pastille d'état du compte), ADR 0002 (jeton de la couture), ADR 0035 (Q6 : un compte, plusieurs
  organisations)
- **Points du CDC :** §7.5 et C3 (cloisonnement), S8 (audit), S10 (droits), §11 (organisations)

## 1. Contexte

Demande de Killian (21/12) : dans la liste des utilisateurs d'une organisation, pouvoir agir sur un membre.
Les actions demandées :

- désactiver ou réactiver son accès ;
- exiger la configuration de la double authentification à la prochaine connexion, ou la réinitialiser ;
- exiger un nouveau mot de passe, ou envoyer un lien de réinitialisation ;
- déconnecter ses sessions, changer son rôle, le retirer de l'organisation.

Elles sont réservées aux rôles propriétaire et administrateur. Aucune ne s'applique à soi-même, et on ne
désactive jamais le dernier propriétaire. Chaque action est auditée, et la personne visée est prévenue par
courriel.

**Point de départ.**

- Better Auth porte les comptes, les sessions, la 2FA (`twoFactor`) et les appartenances (`member`).
- Le plugin `admin` existe, mais il est réservé à l'administrateur de l'**instance** : `banned` vaut pour
  tout le compte.
- Le changement de rôle et le retrait passaient déjà par les endpoints du plugin `organization`, gardés par
  `guard` (`ONLY_OWNER_MANAGES_OWNERS`).

## 2. Contrainte de cloisonnement

**Un compte peut appartenir à plusieurs organisations** (ADR 0035, Q6 : le cas du MSP). Or tout ce que
l'issue appelle « le compte » est commun à toutes ces organisations : le bannissement, le mot de passe, la
2FA et les sessions.

Avec un bannissement global, l'administrateur de l'organisation A couperait la personne dans l'organisation
B. Il pourrait aussi réinitialiser la 2FA d'un propriétaire de B. Ce serait une fuite de cloisonnement
(§7.5), que le test C3, centré sur les ressources de B, ne verrait pas.

## 3. Options et décision sur le périmètre

| Option | Effet | Retenue |
|---|---|---|
| Tout sur le compte (bannissement global, 2FA, sessions) | Simple, mais l'admin de A agit sur l'accès à B | non |
| Tout refusé dès que le compte appartient à une autre organisation | Sûr, mais un MSP ne peut plus désactiver un technicien partagé | non |
| **Par appartenance** | La désactivation porte sur `member` ; ce qui affaiblit le compte entier est refusé s'il est partagé | **oui** |

Détail de l'option retenue :

- **Désactiver ou réactiver** porte sur l'appartenance (colonne `member.disabledAt`). Une appartenance
  désactivée :
  - n'est jamais choisie comme organisation active à la connexion, et `set-active` la refuse
    (`MEMBERSHIP_DISABLED`) ;
  - ne donne aucun rôle dans le jeton de la couture (`org_id` et `org_role` à `null`) ni dans les jetons
    MCP (`enabledOrganizations`) ;
  - est refusée par la garde des routes de la console.

  Si toutes les appartenances du compte sont désactivées, la connexion est refusée (`ACCOUNT_DISABLED`).
  Les autres organisations du compte ne sont pas touchées.

  Trois garde-fous complètent la désactivation :
  - **l'administrateur de l'instance** se connecte toujours, sans organisation active : un propriétaire
    d'organisation ne le verrouille pas dehors ;
  - **un propriétaire désactivé ne compte pas** comme propriétaire. Better Auth, qui compte tous les
    propriétaires, est doublé par la garde : départ (`leave`), retrait et rétrogradation du dernier
    propriétaire **actif** répondent `LAST_OWNER` ;
  - tout `/organization/*` est refusé (`MEMBERSHIP_DISABLED`) si l'appartenance à l'organisation active est
    désactivée. C'est une défense en profondeur : ces sessions sont déjà supprimées à la désactivation.
- **Changer le rôle ou retirer** : inchangé, le plugin `organization` porte déjà sur l'appartenance.
- **Réinitialiser la 2FA et déconnecter toutes les sessions** affaiblissent ou coupent le compte entier.
  Ces actions sont refusées (`ACCOUNT_MANAGED_ELSEWHERE`) dans deux cas : la personne est aussi membre d'une
  autre organisation, ou elle est administratrice de l'instance. Elles restent alors à l'administrateur de
  l'instance (plugin `admin`).
- **Exiger la 2FA, exiger un nouveau mot de passe, envoyer un lien de réinitialisation** ne font que
  renforcer le compte. Ces actions sont permises même sur un compte partagé :
  - la 2FA et le mot de passe valent pour tout le compte ;
  - n'importe qui peut déjà demander un lien de réinitialisation par « Mot de passe oublié ».

**Coût assumé.** Le code `ACCOUNT_MANAGED_ELSEWHERE` révèle à l'administrateur de A que la personne
appartient à au moins une autre organisation. Il ne dit ni laquelle ni combien. Le refuser sans le dire
rendrait le refus incompréhensible.

## 4. Exigences sur le compte (2FA, mot de passe)

Deux colonnes `user.additionalFields` de Better Auth, `input: false`, jamais saisies par le client :

- `passwordChangeRequired` : levée par un `/change-password` ou un `/reset-password` réussis (crochet
  `after`) ;
- `twoFactorRequired` : jamais levée. Tant que la 2FA n'est pas active, l'exigence est en attente, et
  `/two-factor/disable` est refusé (`TWO_FACTOR_REQUIRED`).

Une exigence en attente bloque la personne **côté serveur**, pas seulement à l'écran (#68) :

- garde de Better Auth : tout chemin hors de `ACCOUNT_SETUP_PATHS` répond 403 `ACCOUNT_SETUP_REQUIRED`
  (`/token` compris). Ces chemins sont : changer le mot de passe, activer la 2FA, lire sa session, se
  déconnecter et couper ses sessions ;
- jeton de la couture : `org_id` et `org_role` à `null`, ce que les services Rust refusent partout ;
- jetons du MCP : `orgs` vide et `role` à `null` à chaque émission, rafraîchissement compris. La connexion de
  l'agent n'est pas coupée : le rafraîchissement suivant rend les organisations une fois le compte sécurisé ;
- garde des routes Nitro (`server/middleware/02.account-guard.ts`) : tout `/api/console/**`, lecture
  comprise.

Quand un nouveau mot de passe est exigé, le mot de passe en vigueur est refusé (`PASSWORD_UNCHANGED`), au
changement comme à la réinitialisation. Il est comparé avant l'endpoint : le lien reste utilisable.

Côté console, le middleware de navigation ne fait que mener la personne à `/account-setup`.

## 5. Preuve d'identité de l'administrateur (#68)

Ces actions sont sensibles : désactiver, réactiver, réinitialiser la 2FA, exiger un nouveau mot de passe,
retirer un membre. Elles exigent une preuve d'identité de moins de 15 minutes (`sessionAuthTime`). C'est la
même fenêtre et la même règle que la validation d'une action d'agent IA par rmm-server.

La preuve est la connexion elle-même (mot de passe, et second facteur s'il est actif), ou un code TOTP saisi
sur la session ouverte (`stepUpAt`). Sinon, la réponse est `REAUTH_REQUIRED`.

L'administrateur sans 2FA doit donc s'être connecté depuis moins de 15 minutes. Exiger sa 2FA à lui aurait
pu laisser une organisation sans personne capable de désactiver un compte compromis. Ce n'est pas une preuve
de second facteur : #68 reste ouvert pour la politique générale.

**Révision du 24 décembre 2026 (#72, première étape de #68).** La même preuve est exigée pour changer un rôle
et pour inviter un administrateur ou un propriétaire. Inviter un technicien ou un lecteur ne la demande pas.
Décision du commanditaire, relayée par le pilote du projet. Le rôle demandé se lit comme Better Auth le lit
(texte, liste, ou liste dont une entrée porte plusieurs rôles).

Une action faite par un administrateur de l'instance sous l'identité d'un membre est inscrite à son nom, le
membre représenté en détail (`impersonatedBy`, `impersonatedUserId`). La règle est commune à tous les journaux
de la console (`server/lib/session-actor.ts`, issue #6).

**Sous l'identité d'un membre, aucune modification (25 décembre 2026).** Décision du commanditaire, relayée par le
pilote : tout refuser, sauf une exception, révoquer un client MCP du membre. Le refus est posé par défaut, comme
pour une session d'agent IA (ADR 0022), et non route par route : une route ajoutée plus tard est couverte.
Réponse : 403 `IMPERSONATION_FORBIDDEN`, audit `auth.impersonation.denied` au nom de l'administrateur réel. La
révocation permise est auditée `mcp_client.revoke`, à son nom aussi ; elle a sa propre liste
(`IMPERSONATION_PERMITTED_CONSOLE_ROUTES`), distincte des exceptions de l'ADR 0022. Lire, changer d'organisation
active, se connecter, se déconnecter et revenir à son compte restent possibles : ces gestes ne touchent que la
session de l'administrateur (`PERMITTED_WHILE_IMPERSONATING` dans `auth.ts`). Le réglage de la fonction par organisation relève de #68.

## 6. Révocation (#67)

À la désactivation d'un compte d'une seule organisation, à la réinitialisation de sa 2FA et à la déconnexion
de ses sessions :

- toutes ses sessions sont supprimées, dans la transaction qui applique l'action ;
- ses appareils de confiance (dispense du code pendant 30 jours) sont oubliés ;
- ses accès OAuth (MCP) sont coupés (`revokeOAuthTokensOfUser`).

Pour un compte partagé, seules ses sessions ouvertes sur l'organisation sont supprimées.

**Fenêtre résiduelle, inchangée (ADR 0002).** Un jeton de la couture déjà émis reste valable jusqu'à son
expiration : 5 minutes au plus, plus la tolérance d'horloge. Les sessions de terminal et de bureau déjà
ouvertes relèvent de #67, qui reste ouvert.

## 7. Mise en œuvre

| Élément | Où |
|---|---|
| Règles, décision pure, route `POST /api/console/members/:memberId/actions` | `apps/console/server/lib/member-admin.ts` |
| Garde Better Auth, connexion, jeton de la couture, levée de l'exigence de mot de passe | `apps/console/server/lib/auth.ts` (`guardMemberAdministration`) |
| Garde des routes de la console | `apps/console/server/lib/account-guard.ts` |
| Règle partagée des exigences | `apps/console/shared/account-requirements.ts` |
| Courriel (Maizzle, FR/EN), lien sur `BETTER_AUTH_URL` | `emails/templates/account-notice.vue`, `accountNoticeMail` |
| Interface | `app/pages/users.vue` (fiche membre), `app/pages/account-setup.vue` |

Détails de la route :

- la cible est un `memberId` résolu dans l'organisation de la session (C1) ;
- les règles sont vérifiées sous verrou (`for update` sur les membres de l'organisation) dans la
  transaction qui applique l'action ;
- chaque action est auditée, refus compris (`member.disable`, `member.two_factor.reset`…).

Pour le lien de réinitialisation, la route appelle `requestPasswordReset` de Better Auth : c'est le même
jeton (30 minutes) et le même courriel que « Mot de passe oublié ». L'administrateur ne voit jamais le lien.
Better Auth ne signale pas un échec d'envoi : `sendPasswordResetLink` relève le résultat réel, et la route
répond `RESET_LINK_NOT_SENT` (audit en échec) si le courriel n'est pas parti.

Envois limités (`RESET_LINK_LIMIT`) : 3 par période de 10 minutes, par administrateur et par personne visée, toutes
organisations confondues. Au-delà,
429 `RESET_LINK_RATE_LIMITED` avec `Retry-After`, audité. Une demande refusée par les règles ne compte pas ; un envoi
en échec compte. Compteurs en mémoire du processus, comme les autres limites de la console.

La réponse porte `notified` : `true`, `false` (envoi raté) ou `null` (aucun courriel prévu : déconnexion des
sessions).

**Langue des courriels.** C'est celle de la console de l'administrateur : le serveur ne connaît pas la
langue de la personne visée.

## 8. Test réel

- `tests/unit/member-admin.spec.ts` : décision pure (droits, soi-même, propriétaires, dernier propriétaire,
  état, cloisonnement, preuve d'identité), exigences, garde des chemins, courriels FR et EN.
- `tests/integration/member-admin.spec.ts`, sur Better Auth réel et PostgreSQL, vérifie :
  - le refus de connexion d'un compte désactivé, et la réactivation ;
  - qu'un compte partagé garde son autre organisation ;
  - le blocage (jeton, routes de la console, Better Auth) tant que le mot de passe n'est pas changé ou la 2FA
    pas activée ;
  - la réinitialisation de la 2FA, le lien de réinitialisation et la déconnexion ;
  - les appareils de confiance oubliés, le mot de passe inchangé refusé, l'échec d'envoi du lien ;
  - la preuve d'identité de moins de 15 minutes (reconnexion ou code TOTP), et l'audit.
- `tests/integration/mcp-oauth.spec.ts` : jetons du MCP d'un compte à sécuriser.
- `tests/component/member-admin.spec.ts` : fiche d'un membre et page « Sécuriser mon compte ».
- `tests/integration/c3-console.spec.ts` : la route est éprouvée par l'organisation A contre chaque membre de
  B, pour chaque action, et classée dans `ROUTES`.
