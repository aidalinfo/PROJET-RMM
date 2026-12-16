# rmm-server-relay — relais des sessions interactives

Relais du terminal interactif (lot 2, mode B de l'annexe C.6), conçu pour servir aussi le bureau
distant (lot 4) et les transferts (lot 6) : CDC §4.3 mécanismes 3, 5 et 6, §7.6, annexe C.3.

## Les deux jambes et les écouteurs

| Jambe | Qui l'ouvre | Écouteur | Authentification |
|---|---|---|---|
| **agent** | l'agent, après l'ordre `OpenChannel` reçu sur son canal de contrôle | **plan agent** : l'**écouteur agents** de `rmm-server-gateway` (`RMM_AGENT_LISTEN`, ouvert à toute IP, TLS 1.3, certificat épinglé par l'agent), chemin `/relay` à côté de `/agent` ; la passerelle établit TLS et WebSocket, lit le `RelayHello` sous les bornes d'un pair anonyme (`Relay::read_agent_hello`, #158), prend une place de jambe, puis apparie (`Relay::pair_agent_leg`) et confie la jambe au relais (`Relay::serve_paired_agent_leg`) | jeton de jambe agent à usage unique (dans `RelayOpen`) |
| **spectateur** | le navigateur du technicien | **plan opérateur** (`RMM_OPERATOR_LISTEN`, derrière le proxy inverse), `GET /api/v1/terminal-sessions/{id}/viewer` | **même chaîne que l'API** : jeton Better Auth, organisation, liste d'IP de l'organisation (S14), capacité « ouvrir un terminal » ; puis jeton de jambe spectateur à usage unique |

La jambe spectateur appartient au plan opérateur : elle n'est servie que par l'écouteur opérateur,
derrière le filtrage par IP (deux fois : proxy inverse et application).

L'URL donnée aux agents (`RelayOpen.url`) est par défaut le chemin seul, `/relay`, que l'agent
résout contre l'adresse de son canal de contrôle : même nom, même port, même certificat, donc aucune
règle de proxy inverse ni de pare-feu de plus (deux noms d'hôte, deux écouteurs : CDC §7.6, annexes
C.1 et C.3). `RMM_RELAY_PUBLIC_URL` (`wss://…`) ne sert que si le plan agent est publié sous un autre
nom. La passerelle borne les jambes agent simultanées (sessions maximales + 64) ; une jambe sans
jeton valable est fermée au bout du délai de `RelayHello`.

## Jetons de jambe

32 octets aléatoires (base64url), **à usage unique**, liés à la session et au rôle de la jambe,
valables 60 s ; le relais n'en garde que l'empreinte SHA-256, comparée en temps constant. Un jeton
rejoué, expiré, d'une autre session ou d'un autre rôle est refusé (fermeture WebSocket `1008`).

## Multiplexage et limites

- Un seul flux part de l'agent ; le relais le diffuse à chaque spectateur (8 au plus). Les entrées
  des spectateurs sont fusionnées vers l'agent. Un spectateur trop lent est déconnecté (`1008`,
  « reconnectez-vous ») plutôt que de ralentir les autres.
- Trames de `MAX_RELAY_FRAME_BYTES` au plus (refus `1009`) ; débit entrant borné par jambe (une
  jambe trop rapide est ralentie, pas coupée).
- Un spectateur ne peut envoyer que des données (frappes), un redimensionnement (1 à 1000 colonnes
  et lignes) ou une fin ; l'agent, des données, la fin du processus et une fin.

## Fin et audit (S8)

- Fin du processus : l'agent envoie `{"type":"exited","exit_code":…}` puis `Close`.
- Un spectateur qui envoie `Close` termine la session pour tous (le processus est tué, enfants
  compris) ; un spectateur qui ferme simplement son WebSocket s'en va seul.
- Une session sans agent après 30 s, ou sans aucun spectateur pendant 60 s, est fermée.
- Durée maximale et inactivité (#99) : toute session est fermée à sa durée maximale
  (`RMM_RELAY_MAX_SESSION_MINUTES`, 8 h par défaut, provisoire), et une session terminal ou bureau
  sans aucune saisie d'un spectateur (frappe ; clavier, souris, texte, presse-papiers) depuis
  `RMM_RELAY_IDLE_MINUTES` (1 h par défaut, provisoire) est fermée. Motifs :
  `durée maximale de session atteinte`, `session inactive : aucune saisie dans le délai`.
- Autorisation du technicien (#99) : la jambe d'un navigateur expire avec le jeton présenté à
  l'ouverture (`exp` + 10 s). Le navigateur la renouvelle sur la jambe (voir « Usage côté
  navigateur », étape 4) ; sans jeton neuf à l'échéance, ou sur un refus, la jambe est fermée
  (`autorisation du technicien expirée`, `autorisation du technicien retirée`) et un
  `relay.denied` (`phase: renewal`) est journalisé au nom du technicien.
- Journal d'audit : `terminal.open` (qui, machine, shell, contexte, taille, IP), `terminal.join`
  (chaque spectateur, en échec fermé : journal indisponible, la jambe est refusée),
  `terminal.leave` (chaque départ, avec sa durée `duration_ms`), `relay.denied` (jeton refusé),
  `terminal.close` (durée `duration_ms`, `opened_at`, `closed_at`, motif, nombre de spectateurs,
  `recording_id` et `recording_truncated` si la session est enregistrée).

## Enregistrement du contenu (ADR 0024)

Si le réglage de l'organisation est actif (activé par défaut), le relais enregistre la sortie, chaque
saisie avec son auteur, les redimensionnements et la fin du processus (`recording.rs`). La jambe ne
fait qu'un `try_send` dans une file bornée ; une tâche par session écrit des lots (2 s ou 64 Kio) dans
`rmm.terminal_recording_chunks`. File pleine, base en échec : l'enregistrement est marqué tronqué et
`terminal.recording.degraded` journalisé, la session continue. Plafonds par session : 20 Mio de
sortie (au-delà, la sortie n'est plus enregistrée, `reason: output_limit` journalisé) et 4 Mio de
saisies encodées (la saisie qui le dépasserait n'est pas transmise, la session est fermée,
`reason: input_limit` journalisé). La relecture sert les lots un à un.
La réponse d'ouverture et chaque accès spectateur portent `recorded` (bandeau de la console).

## Usage côté navigateur (console)

1. Ouvrir la session :

   ```http
   POST /api/v1/machines/{machine_id}/terminal-sessions
   Authorization: Bearer <jeton Better Auth>
   Content-Type: application/json

   {"shell": "powershell", "context": "system", "cols": 120, "rows": 30}
   ```

   `context` est obligatoire (`system` ou `logged_on_user`). Réponses : `201` avec
   `{session_id, machine_id, shell, context, viewer: {session_id, token, expires_in_secs, path,
   subprotocol, relay_protocol_version}}` ; `409 machine_offline` (rien n'est mis en file) ;
   `404` ; `403` ; `503 relay_busy`.

   Pour un spectateur de plus : `POST /api/v1/terminal-sessions/{session_id}/viewers` → `201`
   avec un nouvel objet `viewer`.

2. Ouvrir la jambe spectateur, sur la même origine que l'API (un navigateur ne peut pas poser
   d'en-tête `Authorization` sur un WebSocket : le jeton Better Auth passe en sous-protocole, jamais
   dans l'URL) :

   ```js
   const ws = new WebSocket(`wss://${location.host}${viewer.path}`,
                            [viewer.subprotocol, `rmm.bearer.${jwt}`])
   ws.binaryType = 'arraybuffer'
   ws.onopen = () => ws.send(JSON.stringify({
     relay_protocol_version: viewer.relay_protocol_version,
     session_id: viewer.session_id,
     role: 'viewer',
     token: viewer.token,
   }))
   ```

   Le serveur choisit le sous-protocole `rmm.relay.v1`. Refus avant l'ouverture : `401` (jeton),
   `403` (IP non listée `ip_not_allowed`, ou rôle sans la capacité), `404` (session inconnue ou d'une
   autre organisation).

3. Échanger des trames **binaires** : un octet de type, puis la charge utile.

   | Octet | Trame | Sens |
   |---|---|---|
   | `0` | données : octets du terminal (UTF-8, séquences VT) | les deux sens (frappes → agent ; sortie → navigateur) |
   | `1` | contrôle, JSON : `{"type":"resize","cols":…,"rows":…}` (navigateur) ; `{"type":"exited","exit_code":…}` (agent) | |
   | `2` | fin, motif en UTF-8 | les deux sens ; reçue, la session est finie |

   Le flux d'un spectateur commence à son arrivée : envoyer un `resize` à l'ouverture fait
   redessiner l'invite.

4. Renouveler l'autorisation de la jambe (#99, `src/authority.rs`) : avant l'expiration du jeton
   Better Auth présenté à l'ouverture, envoyer en **texte** un jeton neuf :

   ```js
   ws.send(JSON.stringify({ type: 'renew', token: nouveauJwt }))
   ```

   Le relais le fait revérifier par l'API, comme une requête : signature et dates, même organisation
   active et même utilisateur, liste d'IP de l'organisation, interrupteurs et capacité de la route
   (`OpenTerminal`, `RemoteControl` ou `TransferFiles`). Accepté, il repousse l'échéance à son `exp`
   + 10 s ; refusé, la jambe est fermée. La console vérifie son jeton toutes les 20 s et envoie
   chaque jeton nouveau (`apps/console/app/utils/viewer-renewal.ts`). Toute autre trame texte après
   le `RelayHello` est une erreur de protocole.

## Bureau distant (lot 4)

API : `POST /api/v1/machines/{id}/desktop-sessions` (capacité `RemoteControl`, sans corps) ouvre la
session, ou **rejoint** celle déjà ouverte sur la machine (`joined: true`) : un seul encodage côté
agent quel que soit le nombre de techniciens. Le consentement (S9) est celui du groupe de la machine
(`prompt` → `ask` pour l'agent, `notify`, `none`) et part avec le nom du technicien.
`POST /desktop-sessions/{id}/viewers` et `GET /desktop-sessions/{id}/viewer` : comme le terminal,
même chaîne (jeton, organisation, liste d'IP, capacité). Les routes du terminal ignorent une session
de bureau et inversement (404).

**Vue seule** (`?view_only=true`, ADR 0020) : l'ordre d'ouverture porte `view_only`, que l'audit
`desktop.open` reprend. Le relais garde le mode de la session et **écarte** toute entrée d'un
spectateur (clavier, pointeur, molette, `release_all`, Ctrl+Alt+Suppr, presse-papiers, `mobile_action`,
`type_text`) sans couper sa jambe ; écran, qualité, image clé, `ping` et `operator_message` passent.
Une session rejointe garde son mode (`view_only` de la réponse). Téléphone Android : le consentement
est toujours `ask`, quel que soit le groupe.

Trames (`rmm_protocol::desktop`) :

| Octet | Trame | Sens |
|---|---|---|
| `0` | image : en-tête vidéo de 24 octets (version, codec H.264 ou tuiles JPEG, drapeau image clé, écran, taille, horodatage, dernière entrée appliquée), puis le corps | agent → navigateurs **seulement** |
| `1` | contrôle JSON `DesktopControl` : entrées, écran, qualité, `request_keyframe`, `ping` (navigateur) ; `screens`, `encoder`, `stats`, `desktop_changed`, `pong` (agent) ; `clipboard` (les deux) | chaque message n'est accepté que de sa jambe et dans ses bornes, sinon la jambe est coupée |
| `2` | fin | les deux sens |

À l'arrivée d'un spectateur, le relais envoie `request_keyframe` à l'agent et ne sert ce spectateur
qu'à partir de la première image clé. Un spectateur de bureau en retard n'est pas déconnecté : il
saute les images en retard, redemande une image clé et repart d'elle. Audit : `desktop.open`,
`desktop.join` (en échec fermé), `desktop.leave` (durée de présence), `desktop.close` (durée).

Bureau affiché (`desktop_changed`) : l'agent ne l'annonce qu'au **changement** de bureau Windows
(bureau sécurisé de l'UAC, de l'écran de verrouillage, de Ctrl+Alt+Suppr). Le relais garde la
dernière annonce de la session et la rejoue à chaque spectateur qui arrive, avant toute autre trame,
ainsi qu'au spectateur en retard qui repart d'une image clé (l'annonce a pu faire partie des trames sautées) :
celui qui ouvre ou rejoint la session pendant une invite UAC voit aussitôt le bandeau « Bureau
sécurisé ». Sans annonce préalable, rien n'est rejoué. Rien ne change pour l'agent : un agent déjà
déployé en bénéficie tel quel.

Numéros des entrées (`input_seq`) et des `ping` (`seq`) : chaque navigateur numérote les siens. Le
relais les remplace, pour l'agent, par des numéros de session croissants (attribués avec la mise en
file vers l'agent, donc dans l'ordre où l'agent les reçoit) et garde la correspondance par jambe
(`src/numbering.rs`). Il réécrit ensuite, pour chaque spectateur, le champ « dernière entrée
appliquée » de l'en-tête des images : le navigateur y lit le numéro de **sa** dernière entrée
appliquée, même si un autre spectateur agit aussi (latence perçue juste). Un `pong` ne revient qu'au
spectateur qui a envoyé le `ping`, avec son numéro. Rien ne change pour l'agent ni pour le navigateur :
un agent déjà déployé fonctionne tel quel. Coût : une copie de chaque image par spectateur (l'agent
n'encode toujours qu'une fois).

## Transfert de fichiers (lot 6)

Un transfert = une session de nature `files`, ouverte par `Relay::open_transfer` (route
`POST /api/v1/machines/{id}/file-transfers`) : le relais envoie `StartFileTransfer` à l'agent (et non
`OpenChannel`). Décision et menaces : `docs/adr/0008-transfert-de-fichiers.md`.

- **Un seul spectateur**, servi par une file bornée **sans perte** (et non la diffusion qui saute les
  trames d'un spectateur lent) : ce que l'agent envoie avant l'arrivée du spectateur l'attend, et un
  spectateur lent ralentit l'agent (contre-pression) au lieu de perdre des octets.
- **Sens imposé** : trames de données du spectateur seulement vers le poste (`to_agent`), de l'agent
  seulement depuis le poste (`from_agent`) ; contrôles vérifiés par rôle (`FilesControl::parse_from` :
  `ready`, `done`, `failed` de l'agent, `abort` du spectateur).
- Débit d'un transfert, dans les deux sens : `transfer_bytes_per_sec` (64 Mio/s par défaut) au lieu
  des débits d'un terminal ou d'un écran.
- Le départ du spectateur termine la session : l'agent garde son fichier temporaire, et la reprise se
  fait par une **nouvelle** session avec le **même** `transfer_id`.
- Audit de fin : **un événement par transfert**, `file.upload` ou `file.download`, avec chemin, sens,
  taille, SHA-256, statut (`completed`, `interrupted`, `integrity_error`, `failed`, `refused`), octets
  gardés, durée et motif ; il attend (10 s au plus) le `FileTransferResult` de l'agent.

Côté navigateur : `apps/console/app/utils/file-transfer.ts` (hello identique au terminal, puis attente de
`ready`, envoi par morceaux de 256 Kio en respectant `bufferedAmount`, reprise, contrôle d'empreinte).

## Tests

- `src/tests.rs` : relais complet en mémoire (deux sens, multiplexage, jetons rejoués ou croisés,
  autre organisation, hors ligne, agent absent, refus de l'agent, spectateur lent).
- `crates/server-api/tests/terminal.rs`, `c3_http.rs`, `roles.rs` : API (ordre, contexte, hors ligne,
  C3, matrice des droits).
- `src/tests.rs` (bureau) : image clé à chaque arrivée, deux spectateurs sur un flux, spectateur en
  retard, messages forgés par un spectateur ; `crates/server-api/tests/desktop.rs` : consentement du
  groupe (trois modes), session rejointe, nature des sessions, S14 sur la jambe spectateur.
- `crates/server/tests/terminal_e2e.rs` : bout en bout avec le vrai binaire, le vrai agent Linux
  (PTY) et un client WebSocket : saisie interactive, redimensionnement, deux spectateurs sur un seul
  flux compté côté agent, fin, audit, hors ligne, S14 avec `X-Forwarded-For` forgé, jetons rejoués
  ou croisés, autre organisation, fausse jambe agent ; la jambe agent passe par le port de
  l'écouteur agents, qui ne sert aucun chemin de la console ni des sondes (`404`).
  Bureau : plateforme de bureau synthétique au-dessus du vrai agent (`rmm_agent::desktop`) — deux
  techniciens sur une session, un seul encodage compté, image clé à chaque arrivée, consentement
  du groupe transmis, presse-papiers, message forgé, S14, audit avec la durée.
