# ADR 0024 — Enregistrement du contenu des sessions terminal

- **Statut :** acceptée
- **Date :** 30 novembre 2026
- **Tâche Sève :** `t_mx3t4i5c4s80`
- **Points du CDC :** S8 (toute action sensible est journalisée), C5 et §7.5 (cloisonnement, test C3),
  S10 (droits) ; ADR 0011 (journal d'audit, rétention), ADR 0022 (actions des agents IA)

## Contexte

Le commanditaire veut « que tout soit loggé, les actions, scripts, accès PowerShell/shell ». Les
exécutions sont journalisées avec leur script intégral, les actions des agents IA aussi (ADR 0022).
D'une session terminal (PowerShell, cmd, sh, bash), le journal ne gardait que l'ouverture, les
arrivées de spectateurs et la fin (`terminal.open`, `terminal.join`, `terminal.close`) : rien de ce qui
a été tapé ni affiché.

Le relais (`crates/server-relay`) voit ces trames **en clair** : la sortie de l'agent (trames `Data`
diffusées aux spectateurs), les entrées des spectateurs (trames `Data` fusionnées vers l'agent) et les
redimensionnements (contrôle `resize`). L'agent des postes n'a rien à changer.

## Options

1. **Enregistrer côté agent** (journal local, remonté ensuite). Écarté : il faudrait toucher les quatre
   agents, garder un fichier sensible sur le poste, et un agent compromis choisirait ce qu'il remonte.
2. **Écrire chaque trame en base depuis la jambe du relais.** Écarté : chaque frappe attendrait la base ;
   une base lente ralentirait la session, une base en panne la couperait.
3. **Capture dans le relais, écriture par lots depuis une tâche à part (retenu).**

## Décision

### Ce qui est capturé

Pour chaque session `Terminal` d'une organisation où le réglage est actif :

- la **sortie** de l'agent, c'est-à-dire ce qui s'affiche (y compris quand aucun spectateur ne regarde) ;
- les **entrées** des spectateurs, c'est-à-dire **chaque touche tapée**, avec l'utilisateur qui l'a
  tapée (plusieurs techniciens peuvent partager une session). **Les mots de passe tapés sont capturés** :
  l'écho est désactivé côté poste, mais les touches passent quand même par le relais ;
- les redimensionnements et la fin du processus (code de sortie).

Les sessions de bureau distant et les transferts de fichiers ne sont pas concernés.

### Format

Un lot est une suite de lignes JSON, une par événement, dans le style d'asciicast v2 (`[t, code, …]`),
avec deux écarts : le temps `t` est un entier en **millisecondes depuis l'ouverture**, et les octets du
terminal sont en **base64** (la sortie d'un terminal n'est pas de l'UTF-8 garanti ; xterm.js rejoue les
octets tels quels).

| code | ligne | sens |
|------|-------|------|
| `o`  | `[t, "o", "<base64>"]` | sortie de l'agent |
| `i`  | `[t, "i", "<base64>", "<utilisateur>"]` | entrée tapée par un spectateur |
| `r`  | `[t, "r", "<colonnes>x<lignes>"]` | redimensionnement |
| `x`  | `[t, "x", <code de sortie ou null>]` | fin du processus |
| `m`  | `[t, "m", "output_limit", "input_limit" ou "dropped"]` | repère de troncature |

`GET /terminal-recordings/{id}/events` rend une ligne d'en-tête (`format`, `version`, `time_unit`,
`data_encoding`, taille initiale `width`/`height`, shell, contexte, auteur, dates, `truncated`), puis les
lots dans l'ordre (`application/x-ndjson`), **servis en flux, un lot à la fois** (#51) : la relecture
ne tient jamais l'enregistrement entier en mémoire. Le délai de requête de 60 s couvre la préparation
de la réponse (droits, audit de la lecture, en-tête), pas l'envoi du corps.

### Écriture : jamais au détriment de la session

- Chemin chaud : un `try_send` dans une file bornée (4096 trames, 16 Mio), jamais d'attente. File
  pleine : la trame n'est pas enregistrée, l'enregistrement est marqué `truncated`, un repère `dropped`
  est écrit et `terminal.recording.degraded` (`reason: queue_full`) est journalisé une fois, depuis une
  tâche à part.
- Une tâche d'écriture par session ouvre l'enregistrement, encode les trames et écrit un lot toutes les
  2 s ou dès 64 Kio. Lot refusé par la base : il est perdu, l'enregistrement est marqué `truncated`,
  `terminal.recording.degraded` (`reason: database_error`) est journalisé, la session continue.
  Ouverture impossible : `reason: create_failed`, rien n'est écrit, la session continue.
- Plafond de **20 Mio de sortie** par session : au-delà, la sortie n'est plus enregistrée (repère
  `output_limit`, `truncated`), les entrées continuent de l'être, et `terminal.recording.degraded`
  (`reason: output_limit`) est journalisé une fois, même après une autre dégradation (#55).
- Plafond de **4 Mio de saisies** par session (#51, décision du commanditaire du 7 décembre 2026),
  compté sur le chemin chaud en taille encodée estimée (base64 et enveloppe de la ligne, auteur
  compris) : la saisie qui le dépasserait n'est **ni enregistrée ni transmise à l'agent**, et la
  session est **fermée** (motif « plafond des saisies enregistrées atteint »). La saisie est la trace
  principale : personne ne tape sans elle. Repère `input_limit`, `truncated`,
  `terminal.recording.degraded` (`reason: input_limit`). Avec les deux plafonds, la taille d'un
  enregistrement est bornée (environ 35 Mio encodés au plus).
- À la fin de la session, le dernier lot et la clôture (heure de fin, compteurs) sont attendus au plus
  10 s avant `terminal.close`, qui porte alors `recording_id` et `recording_truncated`. `terminal.open` porte `recorded`.

Bornes : `RecordingLimits` de `RelayConfig`.

### Stockage

Migration `0017_enregistrement_terminal` :

- `rmm.org_terminal_recording` : réglage par organisation (`enabled`, défaut `true` ; absence de ligne =
  activé) ;
- `rmm.terminal_recordings` : un enregistrement par session (identifiant = celui de la session),
  `organization_id`, `machine_id`, `opened_by`, `opened_at`, `closed_at`, shell, contexte, taille
  initiale, `bytes_out`, `bytes_in`, `truncated` (ne repasse jamais à faux) ;
- `rmm.terminal_recording_chunks` : lots (`recording_id`, `seq`, `organization_id`, `data bytea`),
  clé étrangère composite vers l'enregistrement de la même organisation, suppression en cascade, en
  ajout seul (déclencheur `rmm.audit_log_append_only` sur `UPDATE`).

Pas de chiffrement supplémentaire en v1 : même niveau de protection que le journal d'audit (base
PostgreSQL, accès cloisonné par organisation dans la couche d'accès). À reconsidérer si les
enregistrements sortent un jour de la base (stockage objet).

### Réglage

« Enregistrer le contenu des sessions terminal », par organisation, **activé par défaut**. Lu par tout
membre (`GET /terminal-recording` : la console affiche le bandeau), changé par owner et admin avec une
capacité dédiée, `ManageTerminalRecording` (`PUT /terminal-recording`), audité
`terminal_recording.update` (nouvelle et ancienne valeur). Il s'applique aux sessions ouvertes ensuite.
Réglage illisible à l'ouverture d'une session (base indisponible) : la valeur par défaut (activé)
s'applique.

### Qui lit, et la trace des lectures

Capacité `ViewAudit` (owner, admin) : `GET /terminal-recordings` (filtres machine, utilisateur qui a
ouvert, dates), `GET /terminal-recordings/{id}` (métadonnées), `GET /terminal-recordings/{id}/events`
(contenu). **Chaque lecture du contenu est journalisée** (`terminal.recording.read`, cible
`terminal_recording`) avant d'être servie. Technicien et observateur : 403. Enregistrement d'une autre
organisation : 404.

### Avertissement

La console affiche « Session enregistrée » dans la fenêtre du terminal quand la session l'est (champ
`recorded` de la session et de chaque accès spectateur) ; l'aide utilisateur de la console dit ce qui
est capturé (mots de passe tapés compris), qui peut le relire et combien de temps. Le texte d'annonce
affiché sur le poste par l'agent n'est pas modifié.

### Rétention

Même durée que le journal d'audit : `RMM_AUDIT_RETENTION_DAYS`. Le planificateur purge au démarrage puis
toutes les heures les enregistrements ouverts avant la rétention (lots compris), **et le journal
d'audit** : la purge de l'ADR 0011 existait (`purge_audit_older_than`) sans être appelée par le service.

## Test réel

- `crates/server-relay/src/tests.rs` (complément #51, #55) : plafond des saisies (session fermée,
  saisie de trop non transmise, repère `input_limit`, audit), débit soutenu d'un spectateur sous le
  plafond, plafond de sortie audité même après une dégradation, `recording_truncated` dans
  `terminal.close`. `crates/server-api/tests/terminal_recordings.rs` : relecture en flux de N lots.
- `crates/server-relay/src/tests.rs` : session simulée (sortie, saisie, redimensionnement, fin),
  auteur de chaque saisie avec deux spectateurs, lots au délai et à la taille, plafond, file saturée
  (base lente : le spectateur reçoit tout sans attendre, `truncated`, une seule dégradation journalisée),
  base en échec, réglage coupé (rien d'enregistré), bureau distant non enregistré.
- `crates/server-core/tests/db_terminal_recordings.rs` : réglage par défaut et audité, lots dans l'ordre
  et compteurs, lots en ajout seul, filtres, purge (lots compris).
- `crates/server-core/tests/c3_etancheite.rs` et `crates/server-api/tests/c3_http.rs` : les trois tables
  et les cinq routes au test d'étanchéité (A ne lit ni ne change rien de B : 404).
- `crates/server-api/tests/terminal_recordings.rs` : session ouverte par l'API enregistrée par le relais
  en base, lecture par l'admin journalisée à chaque fois, 403 pour technicien et observateur, réglage
  coupé par l'admin (403 pour le technicien) puis session non enregistrée. `roles.rs` : matrice des
  droits.
- Console : composants du réglage, du bandeau, de la liste et de la relecture.

## Conséquences

- Les mots de passe tapés dans un terminal sont lisibles par les owners et admins de l'organisation
  pendant la durée de rétention. Pour une saisie qui ne doit pas l'être, couper le réglage avant
  d'ouvrir la session (le changement est lui-même journalisé).
- La vue « Saisies » de la console regroupe les touches tapées en lignes par utilisateur ; l'édition de
  ligne (retour arrière, flèches, complétion) n'y est pas rejouée : la relecture de l'écran fait foi.
- Volume : au plus 20 Mio de sortie et 4 Mio de saisies encodées par session. Le nombre de sessions
  simultanées est borné par organisation (32), mais pas le cumul dans le temps : pas de quota par
  organisation ni d'espace disque global en v1, à surveiller avec la rétention choisie.
- Une session terminal dont les saisies atteignent leur plafond est fermée : le technicien en ouvre une
  nouvelle (enregistrée à part).
