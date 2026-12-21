# Audits de sécurité Mythos : coût, issues et reste à faire

Ce fichier répond à trois questions : combien ont coûté les audits de sécurité menés avec le modèle Mythos et
les corrections qui ont suivi (temps et tokens), combien d'issues ces audits ont ouvertes, et ce qu'il reste à
auditer. Le détail zone par zone, qui fait foi, est dans le [registre de couverture](registre-couverture.md).

## Coût et issues

Les mesures ci-dessous sont produites par `node tools/securite/cout-audits.mjs --write`, à lancer à la fin de
chaque campagne sur le poste qui a lancé les sessions : les historiques de Claude Code n'existent que là. Le
script lit aussi l'historique git et les issues GitHub (`gh`).

Ce qui est compté :

- **Mythos, tout le projet** : toutes les réponses Mythos des sessions du projet, audits ou non.
- **Audits** : sessions Mythos rattachées à une campagne par leur consigne. Seules leurs réponses Mythos
  comptent.
- **Corrections (Opus)** : sessions dont la tâche Sève a intégré un commit qui traite une issue de sécurité
  (issue citée dans le titre du commit, ou « prend l'issue GitHub #n »).
- **Pilotage (Opus)** : sessions dont la tâche a ouvert les sessions d'audit ou de correction.
- **Issues** : issues GitHub portant un label de campagne (`JJMMAA`). Une issue relevée par plusieurs
  campagnes compte dans la première. **Ouvertes** : créées par l'audit. **Traitées** : fermées sur GitHub
  (une fermeture « non retenue » est signalée à part, ce n'est pas un correctif). **Encore ouvertes** : le
  reste, à corriger ou à établir.
- **Constats relevés** : constats du `constats.json` du rapport de la campagne (hors dépôt,
  `~/audits-securite/projet-rmm/`), rejetés exclus ; entre parenthèses, ceux « à valider ». Seuls les rapports
  au format à tableaux (« Confirmés », « À valider »), à partir de `081226`, en donnent un compte complet ;
  les autres campagnes sont « non relevé ». Un constat ne devient pas toujours une issue : il peut compléter
  une issue existante par un commentaire, ou attendre sa publication.

Lecture des colonnes :

- **Temps actif** : somme des écarts de moins de 10 minutes entre deux réponses du modèle, sous-agents
  parallèles confondus ; c'est le temps où le travail avançait, sans les attentes. **Cumulé** additionne les
  sessions ; **au mur** compte une seule fois les sessions menées en parallèle. **Durée écoulée** (détail) :
  de la première à la dernière réponse, attentes comprises.
- **Temps humain** : pour chaque question qu'un agent t'a posée sur la marche à suivre (dernier paragraphe
  d'une réponse qui contient « ? », ou outil de question à choix), le délai jusqu'à ta réponse. C'est un
  temps d'attente de réponse : il comprend la réflexion mais aussi ce que tu faisais d'autre entre-temps.
  Une attente de plus de 4 h est comptée comme une absence, hors du cumul. « Messages tapés » compte tes
  messages, hors messages automatiques du pilote et de Sève Desktop.
- **Sorties** : tokens écrits par le modèle. **Entrées neuves et cache écrit** : tokens lus pour la première
  fois. **Cache lu** : contexte relu depuis le cache à chaque requête, facturé bien moins cher ; c'est la
  plus grosse masse mais pas le coût principal.

Limites :

- La campagne `291126` (premier audit) n'a pas d'historique Mythos sur le poste : ses issues sont comptées,
  pas son coût. `041226` a été interrompue par le quota, puis reprise le 07/12 sous le même label.
- `111226` : ses constats sont restés sans issue jusqu'au 21/12 (la session s'était arrêtée sur une question
  sans réponse), puis ont été publiés par une session Mythos dédiée, comptée dans le coût de la campagne :
  16 issues (#280 à #295), 2 commentaires (#49, #87), et V5 non publié car corrigé depuis (`512536da`).
- Les corrections faites depuis un autre poste (sessions d'autres développeurs) ne sont pas mesurées. Elles
  expliquent l'écart entre les issues fermées et les issues traitées par une session de ce poste.

<!-- debut:mesures (généré par tools/securite/cout-audits.mjs, ne pas éditer à la main) -->

Mesuré le 2026-12-21 sur les historiques de session Claude Code du poste de pilotage.

### Synthèse

| | Sessions | Temps actif cumulé | Temps actif au mur | Tokens hors cache lu | Cache lu |
|---|---|---|---|---|---|
| **Mythos, tout le projet** (2026-12-04 → 2026-12-21) | 24 | 6 h 11 | 5 h 25 | 30,22 M | 567,10 M |
| dont audits de sécurité | 21 | 5 h 31 | 4 h 57 | 29,72 M | 559,94 M |
| Corrections des issues (Opus) | 22 | 10 h 26 | 6 h 15 | 6,93 M | 334,24 M |
| Pilotage des audits et corrections (Opus) | 4 | 1 h 42 | 1 h 42 | 2,18 M | 42,83 M |

Issues de sécurité ouvertes par les audits : **116**. Traitées (fermées) : **69**. Encore ouvertes : **47**. Parmi les traitées, 55 l'ont été par une session de correction de ce poste.
Hors campagne (titre « sécurité(… » sans label de campagne) : 3 issues, non comptées.
Constats relevés par `081226`, `111226`, `211226` (seules campagnes dont le rapport les compte) : **59**, pour 40 issues ouvertes par ces campagnes. Les autres sont devenus des commentaires sur des issues existantes, ou n'ont pas encore été publiés.

### Temps humain

Questions posées par les agents sur la marche à suivre (choix d'un correctif, publication, intégration) et délai de réponse. Les attentes de plus de 4 h sont des absences, comptées à part.

| | Sessions | Messages tapés | Questions de l'agent | Temps de décision cumulé | Médiane | Plus longue | Absences (> 4 h) |
|---|---|---|---|---|---|---|---|
| Audits (Mythos) | 21 | 31 | 6 | 1 h 08 | 0 min | 63 min | 0 |
| Corrections (Opus) | 22 | 12 | 14 | 2 h 41 | 7 min | 39 min | 0 |
| Pilotage (Opus) | 4 | 47 | 7 | 1 h 22 | 1 min | 77 min | 1 |
| **Total** | 47 | 90 | 27 | 5 h 11 | 2 min | 77 min | 1 |

### Audits par campagne

| Campagne | Jours | Sessions | Requêtes (dont sous-agents) | Temps actif | Constats relevés (à valider) | Issues ouvertes | Traitées | Encore ouvertes | Sorties | Entrées neuves et cache écrit | Cache lu |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `291126` | non mesurée | | | | non relevé | 40 | 36 | 4 | | | |
| `041226` | 2026-12-04 → 2026-12-07 | 6 | 818 (513) | 1 h 32 | non relevé | 25 | 21 | 4 | 0,89 M | 7,38 M | 127,54 M |
| `071226` | 2026-12-07 | 8 | 311 (0) | 0 h 47 | non relevé | 3 | 3 | 0 | 0,24 M | 1,93 M | 55,70 M |
| `081226` | 2026-12-08 | 1 | 241 (202) | 0 h 20 | 9 (2) | 5 | 4 | 1 | 0,29 M | 2,33 M | 41,37 M |
| `101226` | 2026-12-10 | 2 | 269 (230) | 0 h 42 | non relevé | 8 | 5 | 3 | 0,31 M | 2,33 M | 52,06 M |
| `111226` | 2026-12-11 → 2026-12-21 | 2 | 682 (566) | 0 h 57 | 19 (5) | 16 | 0 | 16 | 0,91 M | 6,88 M | 123,61 M |
| `211226` | 2026-12-21 | 2 | 793 (696) | 1 h 13 | 31 (6) | 19 | 0 | 19 | 0,93 M | 5,29 M | 159,66 M |
| **Total** | | 21 | 3 114 (2 207) | 5 h 31 | | 116 | 69 | 47 | 3,58 M | 26,14 M | 559,94 M |

### Issues par campagne et gravité

Une issue relevée par plusieurs campagnes compte dans la première. Entre parenthèses : encore ouvertes.

| Campagne | critique | haute | moyenne | basse | sans gravité | Total |
|---|---|---|---|---|---|---|
| `291126` | 0 (0) | 1 (0) | 8 (0) | 31 (4) | 0 (0) | 40 (4) |
| `041226` | 0 (0) | 0 (0) | 7 (1) | 18 (3) | 0 (0) | 25 (4) |
| `071226` | 0 (0) | 0 (0) | 1 (0) | 2 (0) | 0 (0) | 3 (0) |
| `081226` | 0 (0) | 0 (0) | 4 (0) | 1 (1) | 0 (0) | 5 (1) |
| `101226` | 0 (0) | 0 (0) | 5 (0) | 3 (3) | 0 (0) | 8 (3) |
| `111226` | 0 (0) | 1 (1) | 8 (8) | 7 (7) | 0 (0) | 16 (16) |
| `211226` | 0 (0) | 0 (0) | 10 (10) | 9 (9) | 0 (0) | 19 (19) |

### Corrections (Opus)

Sessions dont la tâche Sève a intégré un commit qui traite une issue de sécurité.

| Session | Début | Commit | Issues | Temps actif | Requêtes | Sorties | Entrées neuves et cache écrit | Cache lu |
|---|---|---|---|---|---|---|---|---|
| `770eb178` | 2026-12-07 10:47 | fix(server-core): clôt les cibles au transfert de machine, audite les paquets, purge les exécutions et étend C3 | #2, #19, #58, #92 | 0 h 42 | 136 | 0,08 M | 0,26 M | 26,35 M |
| `a4533338` | 2026-12-07 10:47 | fix(server-gateway): borne l'admission, l'audit, le débit et l'inventaire des agents | #3, #4, #5, #17, #94 | 0 h 50 | 83 | 0,10 M | 0,26 M | 15,85 M |
| `3fde4dec` | 2026-12-07 10:55 | fix(server-relay): plafonne les saisies enregistrées, audite le plafond et les spectateurs, borne les tuiles JPEG | #28, #51, #54, #55 | 0 h 20 | 69 | 0,05 M | 0,22 M | 12,24 M |
| `7c7f88ab` | 2026-12-07 10:55 | fix(server-api): borne le suivi des exécutions, audite les fichiers et les refus, garde l'arrêt après coupure | #7, #29, #31, #57, #59, #93 | 0 h 39 | 135 | 0,09 M | 0,33 M | 32,36 M |
| `5697b96d` | 2026-12-07 10:56 | fix(mcp): bloque la console pendant le dépannage visuel, borne les demandes d'action et audite les saisies de l'IA | #49, #89, #91 | 0 h 21 | 114 | 0,06 M | 0,24 M | 21,00 M |
| `7ee175e6` | 2026-12-07 10:56 | fix(console): coupe MCP et OAuth à la révocation et sous usurpation, durcit audit et suppression d'organisation | #6, #8, #21, #24, #32, #56, #85, #90, #95 | 0 h 31 | 100 | 0,09 M | 0,31 M | 22,83 M |
| `8002336b` | 2026-12-07 12:59 | fix(server-relay): revérifie le technicien pendant les sessions du relais et coupe les téléchargements des machines désactivées | #18, #99 | 0 h 18 | 103 | 0,07 M | 0,31 M | 18,52 M |
| `e176022a` | 2026-12-07 13:00 | fix(console): durcit la facturation Stripe, les en-têtes HTTP et le marqueur d'organisation interne | #23, #25, #26, #27, #100 | 0 h 14 | 52 | 0,05 M | 0,18 M | 7,27 M |
| `5b269866` | 2026-12-07 13:00 | fix(agent): durcit le terminal, l'arrêt des scripts, l'assistant de bureau et l'installation Windows | #13, #14, #15, #16 | 0 h 25 | 97 | 0,07 M | 0,23 M | 17,98 M |
| `75ab6b8d` | 2026-12-07 13:33 | fix(deploy): masque les secrets des journaux de Caddy, durcit Compose et la restauration | #20, #34, #35, #36, #37, #102 | 0 h 46 | 173 | 0,16 M | 0,64 M | 32,79 M |
| `fbe3b196` | 2026-12-07 13:33 | fix(ci): analyse de secrets, signature vérifiée, outils figés par empreinte et audit planifié | #38, #39, #40, #41 | 0 h 51 | 104 | 0,10 M | 0,29 M | 22,92 M |
| `1e532746` | 2026-12-07 13:34 | fix(agent-android): coupe la session au verrouillage et signale la session sans accessibilité | #86, #87 | 0 h 30 | 56 | 0,04 M | 0,17 M | 8,43 M |
| `1159a5df` | 2026-12-07 14:50 | fix(landing): three.js servi par l'image et politique de contenu | #23, #25, #26, #27, #100, #103 | 0 h 05 | 34 | 0,02 M | 0,12 M | 3,76 M |
| `5da9c26f` | 2026-12-07 14:51 | fix(server-api): garde par défaut pendant le dépannage visuel IA et audit des fichiers détaché de la connexion | #7, #49 | 0 h 35 | 67 | 0,04 M | 0,16 M | 10,17 M |
| `443ee107` | 2026-12-07 14:59 | fix(landing): polices servies par l'image, plus de Google Fonts | #103 | 0 h 06 | 49 | 0,04 M | 0,14 M | 6,30 M |
| `fb04010a` | 2026-12-07 16:07 | fix(console): audite chaque refus de la garde des sessions IA et permet la reconnexion | #49 | 0 h 24 | 70 | 0,07 M | 0,37 M | 13,78 M |
| `a0736482` | 2026-12-08 09:36 | fix(console): garde la console pendant le dépannage visuel d'un agent IA | #105 | 0 h 32 | 138 | 0,10 M | 0,43 M | 20,23 M |
| `49701da9` | 2026-12-08 09:53 | fix(ci): Trivy bloquant sur CRITICAL avant la publication des images et contrôle structurel de la configuration gitleaks | #38, #41 | 0 h 06 | 22 | 0,03 M | 0,10 M | 2,15 M |
| `952f54b3` | 2026-12-08 09:53 | fix(deploy): rôle PostgreSQL rmm_console_data pour les tables du parc, rmm sans accès au schéma rmm | #22 | 1 h 04 | 83 | 0,07 M | 0,22 M | 15,74 M |
| `05c51511` | 2026-12-08 10:29 | fix(agent-windows): un événement illisible ne rend plus toute la page du journal illisible | #41, #104 | 0 h 14 | 30 | 0,02 M | 0,11 M | 3,08 M |
| `23d07836` | 2026-12-08 10:41 | feat(server-api): audite chaque refus 409 ai_session_open de la console pendant une session d'agent IA | #49 | 0 h 12 | 65 | 0,05 M | 0,19 M | 10,44 M |
| `9cf50ca9` | 2026-12-08 10:44 | feat(journaux): signale l'événement réduit et sa date illisible, de l'agent Windows à la console | #104 | 0 h 39 | 66 | 0,05 M | 0,18 M | 10,07 M |

### Détail des sessions d'audit

| Session | Campagne | Début | Durée écoulée | Temps actif | Requêtes (dont sous-agents) | Sorties | Entrées neuves et cache écrit | Cache lu |
|---|---|---|---|---|---|---|---|---|
| `e7d81b0c` | `041226` | 2026-12-04 09:12 | 0 h 22 | 0 h 22 | 160 (138) | 0,19 M | 1,16 M | 25,32 M |
| `0c754476` | `041226` | 2026-12-04 09:48 | 5 h 42 | 0 h 28 | 451 (375) | 0,53 M | 4,95 M | 65,84 M |
| `49c6c512` | `041226` | 2026-12-07 08:26 | 1 h 58 | 0 h 08 | 51 (0) | 0,04 M | 0,44 M | 7,91 M |
| `956aa0f3` | `041226` | 2026-12-07 09:54 | 0 h 30 | 0 h 04 | 34 (0) | 0,02 M | 0,13 M | 4,08 M |
| `ffefbed4` | `071226` | 2026-12-07 10:23 | 0 h 03 | 0 h 03 | 18 (0) | 0,02 M | 0,11 M | 1,84 M |
| `481fb3d4` | `071226` | 2026-12-07 10:23 | 0 h 04 | 0 h 04 | 26 (0) | 0,02 M | 0,11 M | 2,78 M |
| `c584043e` | `071226` | 2026-12-07 10:24 | 0 h 03 | 0 h 03 | 14 (0) | 0,02 M | 0,10 M | 1,37 M |
| `763fd73e` | `041226` | 2026-12-07 10:24 | 0 h 10 | 0 h 10 | 69 (0) | 0,06 M | 0,27 M | 13,36 M |
| `2e4776cc` | `041226` | 2026-12-07 11:41 | 1 h 08 | 0 h 18 | 53 (0) | 0,05 M | 0,43 M | 11,03 M |
| `af3f078e` | `071226` | 2026-12-07 14:23 | 0 h 09 | 0 h 09 | 62 (0) | 0,05 M | 0,32 M | 12,07 M |
| `1e833d08` | `071226` | 2026-12-07 14:24 | 0 h 07 | 0 h 07 | 38 (0) | 0,03 M | 0,45 M | 6,70 M |
| `b4953631` | `071226` | 2026-12-07 14:58 | 0 h 06 | 0 h 06 | 49 (0) | 0,03 M | 0,25 M | 9,61 M |
| `225ddacc` | `071226` | 2026-12-07 14:58 | 0 h 09 | 0 h 09 | 57 (0) | 0,04 M | 0,30 M | 12,53 M |
| `908e9384` | `071226` | 2026-12-07 14:58 | 0 h 07 | 0 h 07 | 47 (0) | 0,04 M | 0,28 M | 8,81 M |
| `60004521` | `081226` | 2026-12-08 11:09 | 1 h 23 | 0 h 20 | 241 (202) | 0,29 M | 2,33 M | 41,37 M |
| `1a77eeb4` | `101226` | 2026-12-10 11:47 | 1 h 25 | 0 h 29 | 131 (108) | 0,16 M | 0,94 M | 21,78 M |
| `3065e440` | `101226` | 2026-12-10 15:39 | 0 h 12 | 0 h 12 | 138 (122) | 0,15 M | 1,39 M | 30,28 M |
| `216c174c` | `111226` | 2026-12-11 09:24 | 5 h 12 | 0 h 47 | 560 (476) | 0,79 M | 6,14 M | 107,67 M |
| `53333810` | `111226` | 2026-12-21 10:17 | 0 h 10 | 0 h 10 | 122 (90) | 0,13 M | 0,74 M | 15,94 M |
| `8e4d096d` | `211226` | 2026-12-21 11:16 | 0 h 36 | 0 h 36 | 335 (293) | 0,44 M | 2,37 M | 60,17 M |
| `434a1941` | `211226` | 2026-12-21 14:36 | 0 h 37 | 0 h 37 | 458 (403) | 0,49 M | 2,91 M | 99,49 M |

Pilotage : `2fe0c51f`, `3a7c8dc6`, `071088eb`, `3d7297f9`.

<!-- fin:mesures -->

## Reste à faire

Résumé du registre de couverture à `8ad6990` (après les deux vagues de `211226`). Environ 90 % du code du dépôt
a été lu de façon suivie, l'essentiel du reste balayé ; les dépendances n'ont été lues que sur les chemins que
le projet atteint ; rien n'a été exécuté. Par ordre de priorité :

0. **Corriger les issues de `211226`** (#296 à #314, et les compléments déposés sur #12, #52, #282, #292, #294,
   #295, #296, #307 et #309). D'abord #310 (un appel de l'outil MCP `desktop_scroll` avec `-2147483648` fait
   tuer `rmm-server`, commun à toutes les organisations : correctif d'une ligne), #296 et son extension (corps
   lu sans borne sur `/api/public/lead` et sur toutes les routes POST de `/api/auth/**`, dont quatre exemptées
   des listes d'IP ; une directive `request_body` dans le Caddyfile couvre les deux) et #302 (la purge de fin de
   contrat efface par cascade l'historique d'une autre organisation après un transfert de machine). Puis #294
   (passée de basse à moyenne : 4 Mio par entrée d'audit), #282 et son extension aux déploiements, et les
   issues de `111226` encore ouvertes (#280 à #295).
1. **Faits à faire établir**, chacun par un essai court :
   - #312 : le proxy d'entrée relaie-t-il `/api/auth/get-session%3F/../organization/list-members` tel quel ?
     Un test d'intégration dans `ip-filter.spec.ts` tranche la console, `caddy/test-proxy.sh` avec
     `curl --path-as-is` tranche Caddy, la même requête en recette tranche le cluster. Si oui, la liste d'IP
     d'une organisation et la fermeture d'une organisation résiliée ne tiennent plus pour `/api/auth/*`.
   - #313 et le volet `\u0000` de #294 : PostgreSQL refuse-t-il l'octet nul dans un `text` et dans un `jsonb` ?
     Deux tests au job `rust-db`.
   - #314 : le serveur X des sessions visées écoute-t-il sur le nom abstrait (`ss -xl` sur un poste X11) ?
   - Restes de la première vague : volet « binaire » de #299 sur une VM Windows et par MDM ; étape `Sockets`
     de la recette Mac de #52 ; question au mainteneur de Sève sur `seve/release` pour un run `untrusted`
     (#12) ; et les `a-valider` de `111226` (#285, #286, #293).
   - Tranchés par la seconde vague : #309 (confirmée, `a-valider` retiré) et #292 (réfutée à Better Auth
     1.7.28 : fermeture proposée avec un test de non-régression, décision humaine).
2. **Reste des dépendances** : `tungstenite` et `tokio-tungstenite` (sources absentes du poste, défauts de
   taille et de tampon non vérifiés), `hyper-util` ; de Better Auth, les flux de connexion (`sign-in`,
   `sign-up`, `password`, `account`, `callback`), les codes de secours et l'OTP du second facteur ; du
   fournisseur OAuth, `introspect`, `userinfo`, l'authentification des clients ; le plugin Stripe hors webhook ;
   pdf-lib, undici, modules Nuxt ; `ksni`, `zvariant`.
3. **Console** : `server/scripts/migrate.ts` et le schéma réel des tables de la console ; `instance-info.ts`,
   `db.ts`, `invitation-key.ts` ; `pages/d/`, `settings/billing.vue`, `ai-actions/*.vue` en lecture suivie ;
   corps des épreuves de `c3-console.spec.ts` ; locales.
4. **Site public** (`apps/landing/`) : pages HTML en lecture suivie (balayées par motif), `site/*.mjs`,
   `vendor/altcha/altcha.js` (empreinte contrôlée, contenu non lu).
5. **Serveur, fichiers non relus depuis `111226`** : corps des routes dont seule la garde a été relevée (liste
   dans [`211226-e`](releves/211226-e.md) et [`211226-f`](releves/211226-f.md)), vie des jambes du relais
   (`leg.rs`, `recording.rs`, `authority.rs`, `files.rs`), `server-auth` (`verifier.rs`, `jwks.rs`),
   `server-tasks` (`campaigns.rs`, `throttle.rs`, `download.rs`) ; le refus par le planificateur d'une machine
   désactivée désignée par identifiant dans une campagne ou un déploiement n'a pas été vérifié.
6. **Restes des agents** : mise à jour de l'agent sous macOS (pas de code propre, comportement à éprouver sur
   un Mac) ; modules de tests.
7. **Livraison** (hors périmètre de la seconde vague) : `caddy/build/go.mod`, `deploy/backup/tests/{ci.sh,run.sh}`,
   `build/agent-windows/tests/ci.sh`, `tools/recette/*.mjs`, `tools/landing-captures/*.mjs`,
   `tools/console-captures/capture.mjs`, `tools/comparatifs/`, tests de `tools/` ; workflows hors delta.
8. **Code modifié depuis `8ad6990`** : `git diff 8ad6990..HEAD --stat -- crates apps packages deploy build`
   donne les zones lues qui ont changé et sont à relire. Les montées de version de dépendances sont à relire
   aussi : les faits de [`211226-d`](releves/211226-d.md) valent pour les versions des fichiers de verrouillage
   de ce sha (#292 et #309 dépendent du comportement de Better Auth 1.7.28).
9. **Faits à établir sur machine réelle** (hors lecture statique) : ce qui demande un Mac, une VM Windows, un
   téléphone ou la configuration de production (entrée du cluster, `RMM_TRUSTED_PROXIES`, scénarios Brevo),
   listé dans les relevés.

À la fin d'une campagne : mettre à jour le registre à partir des relevés, réécrire ce résumé, puis relancer
le script de mesure.
