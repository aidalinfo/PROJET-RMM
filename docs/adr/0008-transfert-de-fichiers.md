# ADR 0008 — Transfert de fichiers : voies, chemins admis et menaces côté agent

- **Statut** : accepté ; agent et protocole, puis relais, API et console (onglet Fichiers) livrés ;
  recette Windows réelle à jouer (voir « Ce qui reste à prouver »)
- **Date** : 2026-11-27
- **Exigences** : CDC lot 6 (500 Mo dans les deux sens, empreinte vérifiée, reprise ou échec propre,
  **jamais de fichier partiel à l'emplacement cible**, chaque transfert audité), §4.3 mécanisme 3
  (relais, aucun port entrant), §7.1 (S1, S3, S7, S8), annexe C.6 (contexte d'exécution explicite).

## Question

L'agent tourne en `SYSTEM` (ou `root`). Le transfert de fichiers lui fait lire, créer, remplacer et
supprimer des fichiers **à la demande d'un technicien distant**. Il faut décider : par où passent les
octets et les ordres ; quels chemins l'agent accepte ; sous quel compte ; comment tenir les garanties du
lot 6 (intégrité, reprise, rien de partiel) ; et ce qu'on refuse pour qu'un utilisateur local du poste ne
puisse pas détourner ces écritures privilégiées.

## Voies

1. **Tout par le canal de contrôle** (morceaux en base64 dans le JSON) : refusé. Il bloquerait les autres
   ordres derrière 500 Mo de données et gonflerait la charge d'un tiers.
2. **Une session de relais « explorateur » ouverte par le navigateur, qui pilote tout** (liste,
   transferts, suppression) : écartée. Le serveur ne verrait les transferts qu'en analysant les trames
   du relais, et l'audit (`file.upload`, `file.download` avec taille, empreinte, chemin, durée) dépendrait
   de cette analyse.
3. **Retenu : opérations courtes par le canal de contrôle, contenu par le relais, un transfert = une
   session.**
   - `ServerMessage::FilesRequest { request_id, context, request }` → `AgentMessage::FilesResponse` :
     `List` (sans chemin : les racines), `CreateDirectory`, `Delete`.
   - `ServerMessage::StartFileTransfer(FileTransfer)` : le serveur crée la session du relais
     (`ChannelKind::Files`), l'agent ouvre sa jambe avec le connecteur épinglé (S3), annonce
     `FilesControl::Ready { offset, size }`, les octets passent en trames `Data`, l'agent conclut par
     `Done { path, digest }` ou `Failed { error }`, et rend `FileTransferResult` sur le canal de contrôle.
     Le serveur connaît chaque transfert dès l'ordre et en reçoit l'issue : c'est là qu'il audite.
   - **Ce que l'audit d'une récupération prouve** (correctif de fin de backlog) : `status: completed`
     sur `file.download` est l'issue rapportée par l'**agent** (tout envoyé, empreinte calculée). Le
     navigateur n'accuse pas réception : le serveur sait qu'il lui a transmis le fichier, pas qu'il
     l'a reçu en entier ni enregistré. Le détail `delivery`, ajouté sans changer `status`
     (rétrocompatible), le dit : `sent_by_server_unconfirmed` (transmis par le serveur, réception
     par le navigateur non confirmée) ou `not_sent` (aucun navigateur n'est venu le chercher ; l'issue
     de l'événement est alors `failure`). Un envoi (`file.upload`) n'en a pas besoin : l'agent y vérifie
     lui-même l'empreinte du fichier reçu.
   - `FilesControl::parse_from(json, rôle)` dit qui a le droit d'émettre quoi (`Ready`, `Done`,
     `Failed` : l'agent ; `Abort` : le spectateur) ; le relais s'en sert pour filtrer.
   - Le transfert occupe une place de canal de l'agent (`MAX_CHANNELS`) et s'interrompt par
     `CloseChannel` sur sa session, comme un terminal ou un bureau.

## Chemins admis

Options étudiées : (a) tout chemin absolu ; (b) racines autorisées configurées sur l'agent ; (c) profil
de l'utilisateur seulement. **Retenu : (a), avec des règles strictes**, parce que le besoin d'assistance
couvre tout le poste (`C:\ProgramData`, journaux, pilotes) et qu'un technicien qui a le droit
`transfer_files` a déjà, par le terminal `SYSTEM`, un accès équivalent. Ce qu'on refuse, c'est
l'**ambiguïté** : un chemin qui ne désigne pas sans détour ce que le technicien voit.

Règles lexicales (`rmm_protocol::files::path`, vérifiables aussi par le serveur avant tout envoi) :

- Windows : seuls les chemins de lecteur `X:\…`, séparateur `\`. Refusés : chemins réseau
  (`\\serveur\partage` : le compte machine s'authentifierait auprès d'un tiers, relais d'identifiants),
  espaces de noms `\\?\`, `\\.\`, `\??\`, flux alternatifs (`fichier:flux`, tout `:` hors lecteur), noms
  réservés (`CON`, `NUL`, `COM1`…, `CONIN$`, même avec extension), composants terminés par `.` ou espace
  (Windows les retire : deux noms pour un fichier), caractères `<>:"/\|?*` et de contrôle.
- Unix : absolu, sans composant vide, `.` ni `..`, sans octet nul.
- Partout : 4 096 octets par chemin, 255 par nom.

Règles sur disque (`rmm_agent::files`, module `disk`) :

- **Pour écrire, lire ou supprimer, le chemin demandé doit déjà être canonique.** Le répertoire parent
  (ou le fichier lu) est canonisé par le système ; si le résultat diffère (lien, jonction, nom court
  8.3, casse), la demande est refusée avec `redirected` et le chemin canonique. La console peut le
  redemander : le technicien sait alors où il écrit. Exemple légitime : `/tmp` sous macOS
  (`/private/tmp`).
- **La cible n'est jamais un lien** : ni lue, ni écrite, ni supprimée à travers (`is_link`). Sous
  Windows, `FileType::is_symlink` couvre les liens symboliques, les jonctions et les points de montage
  (points d'analyse « substituts de nom »). Les autres points d'analyse (fichiers OneDrive à la demande,
  déduplication) ne redirigent pas un nom : ils restent admis.
- **La liste d'un répertoire suit les liens** (lecture seule) et rend le chemin canonique ; les entrées
  qui sont des liens sont marquées `link` et ne sont pas suivies.
- Suppression : un fichier ou un répertoire **vide**, jamais récursive, jamais un lien.
- Création de répertoire : un niveau, parent existant et canonique.

## Garanties du transfert

- **Rien de partiel à la cible.** Les octets vont dans `.rmm-<transfert>.part`, voisin de la cible (même
  volume : renommage atomique), créé avec `create_new` (échoue si un objet, lien compris, occupe déjà le
  nom), `0600` sous Unix. À la fin : taille et SHA-256 comparées à l'attendu, synchronisation sur disque,
  permissions finales (fichier neuf : `0644` sous Unix ; ACL héritée du répertoire sous Windows), puis mise en place.
  Sans écrasement, la mise en place passe par un lien physique, qui échoue si la cible est apparue
  entre-temps (repli vérification puis renommage sur FAT/exFAT) ; avec écrasement, par `rename`.
- **Un écrasement garde les droits du fichier remplacé** (Linux et macOS, issue #159, décembre 2026) :
  propriétaire, groupe et mode, plus la liste d'accès POSIX sous Linux (avec elle, les bits de groupe du
  mode sont son masque : reprendre le mode seul ouvrirait la lecture au groupe propriétaire). Une liste
  par défaut du répertoire n'est pas ajoutée à un fichier qui n'en avait pas.
  - Les droits sont lus sur un descripteur ouvert avec `O_NOFOLLOW`, puis posés sur le temporaire encore
    en `0600`, avant le renommage : propriétaire et groupe, liste d'accès, mode en dernier. Le nouveau
    contenu n'est donc à aucun moment lisible plus largement que l'ancien.
  - Un temporaire repris repasse en `0600` avant toute écriture (un arrêt brutal a pu le laisser avec
    ses droits finals) ; si le système de fichiers le refuse, l'envoi reprend de zéro.
  - Setuid, setgid et « sticky » ne sont **pas** repris : le nouveau contenu n'hérite pas d'un privilège
    accordé à l'ancien.
  - Droits relus après leur pose : le fichier n'est jamais plus ouvert que l'ancien. Un mode **plus
    restrictif** est admis (des systèmes de fichiers masquent des bits) ; sur un volume macOS monté sans
    propriétaires (`MNT_IGNORE_OWNERSHIP`, disques externes), propriétaire et groupe ne se comparent pas.
  - Droits impossibles à reposer : échec, temporaire supprimé, cible intacte. Droits de la cible modifiés entre leur lecture et le
    renommage : échec `changed`, cible intacte.
  - Non repris : listes d'accès de macOS et NFSv4, étiquette SELinux, autres attributs étendus.
  - Windows : inchangé (ACL héritée du répertoire) ; le cas d'une ACL explicite sur le fichier remplacé
    reste à trancher.
- **Intégrité** : empreinte fausse → temporaire supprimé, `IntegrityError`, rien de visible. Trop
  d'octets → faute de protocole, temporaire supprimé.
- **Reprise** : une coupure (relais perdu, spectateur parti, `CloseChannel`, arrêt de l'agent) garde le
  temporaire et rend `Interrupted { received }`. L'ordre suivant, **même `transfer_id`**, reprend au plus
  à `resume_from` et au plus à ce qui est réellement gardé (le surplus est tronqué) ; l'agent re-hache le
  début gardé et annonce le décalage retenu dans `Ready`. Depuis le poste, l'agent reprend à
  `resume_from`, re-hache le début, et `Done` porte l'empreinte du **fichier entier** : la destination
  la compare à son propre assemblage, ce qui détecte aussi un fichier modifié entre deux tentatives.
- **Un temporaire n'est repris que si c'est bien celui de l'agent** (issue #11, décembre 2026). L'objet
  ouvert est contrôlé sur son descripteur, **avant** tout changement de mode, troncature ou écriture :
  fichier ordinaire, un seul lien physique, et même objet (volume et numéro) que celui que désigne encore
  le nom du temporaire, relu après l'ouverture. Si un contrôle échoue, le nom est retiré (jamais le
  contenu visé) et l'envoi repart de zéro dans un temporaire neuf ; la console l'apprend par `Ready`. Une
  erreur du système à l'ouverture ou au relevé fait échouer l'envoi, sans rien modifier.
  - Linux et macOS : le fichier doit aussi appartenir au compte du service, sauf sur un volume macOS monté
    sans propriétaires. Sur tout montage qui présente un autre propriétaire (NFS qui remplace root, CIFS
    avec `uid=`…), un envoi coupé repart donc toujours de zéro.
  - **Course résiduelle acceptée sous Unix**, très étroite : `lstat` résout le nom puis lit le nombre de
    liens. Un utilisateur qui retire le lien avant `fstat`, le repose, puis le retire de nouveau entre ces
    deux temps de `lstat`, passe le contrôle. Il doit pouvoir créer un lien vers le fichier visé.
  - Windows (`rmm_agent_windows::files`) : ouverture **sans partage de suppression** (aucun nom du fichier
    ne peut être retiré ni renommé tant qu'il est ouvert, donc pas la course d'Unix) et avec
    `FILE_FLAG_OPEN_REPARSE_POINT`, contrôle par
    `GetFileInformationByHandle` ; tout point d'analyse est refusé, comme un numéro de fichier que le
    système ne sait pas donner sur 64 bits (ReFS). Le propriétaire n'est pas contrôlé.
- **Abandon** (`Abort` du spectateur) : temporaire supprimé.
- **Fin par l'utilisateur du poste** (icône des sessions, ADR 0021) : abandon définitif, pas une coupure.
  Prise en compte jusqu'à la mise en place du fichier, et jusqu'à la fermeture de la jambe après une coupure.
  Temporaire supprimé, `failed` de code `cancelled_by_user` (une console antérieure le lit comme une
  erreur inconnue, sans reprise non plus). L'agent retient en mémoire les 256 derniers `transfer_id`
  ainsi arrêtés et refuse leur reprise : la console peut ne pas avoir reçu `failed`. Un nouveau transfert
  demandé par le technicien a un autre identifiant et reste possible (#288). Un transfert déjà conclu
  (`Completed`) quand le clic arrive n'est pas retenu : rien n'a été arrêté (#371).
- **Dernier contrôle** (`done`, `failed`) : au plus 30 s pour partir, et 2 s après une annulation (clic,
  reprise, `CloseChannel`) ; un relais qui ne lit plus ne retient pas le transfert (#371).
- **Ménage** : à chaque transfert vers un répertoire, les `.rmm-*.part` de plus de 7 jours y sont
  supprimés (jamais à travers un lien).
- Un même `transfer_id` ne tourne jamais deux fois à la fois. **Une nouvelle demande du même
  `transfer_id` supplante l'exécution en cours** (reprise juste après une coupure : la jambe coupée peut
  sembler vivante jusqu'aux délais TCP, et la console relance aussitôt) : l'agent annule l'ancienne
  exécution, qui garde son temporaire et rend `Interrupted` ; la nouvelle attend qu'elle ait rendu la
  main (au plus 10 s, sinon `busy`), puis reprend à ce qui est gardé. Un envoi bloqué sur un relais qui
  ne lit plus est annulable, et la fermeture d'une jambe est bornée (2 s). Décision prise après la
  recette sur VM Windows (reprises 2 à 4 en `busy`, 2026-11).
- **Chaque résultat nomme sa session du relais** (`FileTransferResult.session_id`, absent des agents
  antérieurs : attribution au seul `transfer_id`). Le relais n'attribue un résultat qu'à sa session :
  celui de l'exécution supplantée ne ferme pas la reprise et ne contamine pas son audit ; un refus de
  l'ordre (`Error` corrélé au transfert) ne vise qu'une session dont l'agent n'a pas encore joint sa
  jambe.
- **Ce que l'agent envoie avant l'arrivée du spectateur lui est remis**, même si l'agent a déjà fini :
  un petit téléchargement (il tient dans la file sans perte) ou un refus immédiat (`failed` : cible
  existante, `busy`, chemin refusé) se termine souvent avant que le navigateur ait ouvert sa jambe. La
  session reste alors joignable (jusqu'à `viewer_grace`) ; le spectateur qui arrive reçoit la file
  (`ready`, données, `done` ou `failed`), puis la fin. Auparavant, la session se fermait : 404 à
  l'ouverture de la jambe, ou fermeture sans motif.

## Plafonds

- Taille d'un fichier : `MAX_TRANSFER_BYTES` = 8 Gio côté agent (le CDC exige 500 Mo au moins). Le
  serveur applique son propre plafond, configurable, plus bas s'il le veut (la maquette affiche 100 Mo :
  c'est un réglage serveur, pas une limite de l'agent).
- Morceaux de l'agent : 256 Kio (`FILE_CHUNK_BYTES`) ; trames du relais : 8 Mio au plus.
- Liste : 5 000 entrées et 1 Mio de noms et chemins (comptés échappés en JSON) pour tenir dans une trame
  de contrôle ; au-delà, `truncated`. 100 000 entrées lues au plus avant tri.
- Canaux simultanés de l'agent : 16 (`MAX_CHANNELS`, partagé avec terminaux et bureaux).

## Compte d'accès

Le contexte est **explicite** dans chaque ordre (`context`, défaut `system` pour un ordre antérieur à ce
champ). **Seul `System` est pris en charge** ; `LoggedOnUser` est refusé avec `unsupported`, sur les
trois systèmes. Accéder aux fichiers sous l'identité de l'utilisateur connecté demanderait de faire
tourner l'accès disque dans un processus de sa session (comme l'assistant du bureau distant) : utile pour
respecter les droits de l'utilisateur, mais sans demande du CDC pour ce lot. À rouvrir si le
commanditaire le demande.

## Menaces et réponses

| Menace | Réponse |
|---|---|
| Un utilisateur local pose un lien ou une jonction pour détourner une écriture `SYSTEM` vers un fichier système | Chemin canonique exigé ; cible jamais un lien ; temporaire en `create_new` ; nouvelle vérification du répertoire juste avant la mise en place |
| Un lien posé d'avance au nom du temporaire | Écarté sans être suivi (`symlink_metadata` puis suppression du lien), puis `create_new` ; reprise ouverte avec `O_NOFOLLOW` sous Unix, `FILE_FLAG_OPEN_REPARSE_POINT` sous Windows |
| Un temporaire gardé remplacé par un lien physique vers un fichier de root ou `SYSTEM` | Nombre de liens et identité contrôlés sur le descripteur avant toute modification ; sinon temporaire neuf (Linux bloque déjà ces liens par défaut, `fs.protected_hardlinks=1`) |
| Chemin réseau, périphérique, flux alternatif, nom réservé | Refus lexical |
| Lecture d'un pseudo-fichier sans fin (`/dev/zero`) | Seuls les fichiers réguliers se lisent, sur la taille relevée à l'ouverture |
| Un fichier restreint (`0600`, `0640`) devient lisible par tous les comptes après un écrasement | Droits du fichier remplacé posés sur le temporaire avant le renommage ; échec sans remplacement sinon |
| Un utilisateur prépare d'avance, dans un répertoire partagé, un fichier au nom attendu, pour rester propriétaire de ce que le technicien y écrase | **Accepté** : il lit et modifie le nouveau contenu, puisque l'écrasement garde le propriétaire. Le technicien n'écrase que sur demande explicite ; pour un contenu sensible, viser un répertoire que l'utilisateur ne peut pas écrire, ou supprimer l'ancien fichier avant l'envoi (fichier neuf : root, `0644`) |
| Remplissage du disque | Plafond de taille ; erreur d'écriture → temporaire supprimé |
| Serveur compromis qui ouvre des transferts sans fin | Plafond de canaux simultanés |
| Spectateur qui se fait passer pour l'agent | `FilesControl::parse_from` par rôle (relais) |
| Fuite de chemins dans les messages | Les erreurs de `std::fs` ne contiennent pas le chemin ; aucun contenu de fichier n'est journalisé |

**Course résiduelle acceptée.** Entre la vérification du répertoire et le `rename` (ou la création du
temporaire), un utilisateur qui **possède** un répertoire du chemin peut le remplacer par un lien. La
fenêtre est réduite (vérification juste avant la mise en place) mais pas fermée : la fermer exige des
opérations relatives à un descripteur de répertoire (`openat`/`renameat` sous Unix,
`SetFileInformationByHandle` avec `RootDirectory` sous Windows), hors de `std`. L'effet borné : le
contenu choisi par le technicien arrive ailleurs dans un répertoire que l'utilisateur pouvait déjà
désigner ; `create_new` empêche d'écraser un fichier existant par le temporaire. À reprendre si la revue
de sécurité (S13) le demande.

## Preuves

Tests portables sous Linux, à chaque `seve test` :

- `crates/protocol/src/files/path.rs` : règles lexicales Unix **et** Windows (chemins réseau,
  périphériques, flux, noms réservés, points et espaces finaux, `..`).
- `crates/protocol/src/files.rs` : formats JSON, compatibilité (`context` absent, code d'erreur inconnu),
  contrôle par rôle, liste au plafond dans une trame de contrôle.
- `crates/agent/src/files/tests.rs` (jambe du relais simulée) : envoi complet sans fichier visible
  pendant le transfert ; coupure au milieu puis reprise au décalage gardé ; reprise en deçà (troncature) ;
  empreinte fausse → temporaire supprimé, rien à la cible ; surplus d'octets ; abandon et annulation ;
  fichier vide ; écrasement seulement sur demande, droits du fichier remplacé conservés (mode,
  propriétaire, liste d'accès) sans setuid ni setgid, échec sans remplacement ; liens refusés (répertoire, cible, temporaire piégé) ;
  récupération avec reprise et empreinte entière ; `busy` ; reprise qui supplante l'exécution en cours,
  exécution qui ne s'arrête pas (`busy` dans le délai), récupération bloquée sur le relais interrompue
  par l'annulation ; ménage des temporaires ; `LoggedOnUser`
  refusé ; liste (tri, types, tailles, parent, racines, troncature) ; création et suppression.
- `crates/agent/src/files/disk.rs` : temporaire remplacé par un lien physique (contenu et mode de la
  victime intacts, envoi repris de zéro), nom retiré ou remplacé après l'ouverture, autre propriétaire
  (sous root seulement). `crates/agent-windows/src/files.rs` : même décision, sur des faits simulés.
- `crates/agent/tests/orders.rs` : liste par le vrai canal de contrôle de l'agent, transfert dont le
  relais est injoignable (`Interrupted`, aucun temporaire laissé).

Côté serveur (tâche serveur du lot 6) :

- `crates/server-relay` : session `files` à spectateur unique et file sans perte, sens imposé, contrôles
  par rôle, audit `file.upload` / `file.download` (tests du relais, `src/tests.rs`, `src/leg.rs`) ;
  téléchargement fini et refus de l'agent avant l'arrivée du spectateur remis à celui-ci, expiration
  sans spectateur, résultat de l'exécution supplantée sans effet sur la reprise ;
- `crates/server-api` : routes `GET /machines/{id}/files`, `POST …/files/directories`,
  `POST …/files/delete`, `POST …/file-transfers`, `GET /file-transfers/{id}/viewer`, capacité
  `transfer_files`, chemins vérifiés selon le système de la machine avant tout envoi, plafond
  `max_file_transfer_bytes` (2 Gio par défaut) ; matrice des rôles (`tests/roles.rs`), C3
  (`tests/c3_http.rs`), `tests/fichiers.rs` ;
- `crates/server/tests/files_e2e.rs` : vrai serveur, vrai agent Linux, « navigateur » WebSocket — envoi
  coupé puis repris **aussitôt** (sans attendre la fin de la tentative coupée), récupération coupée
  puis reprise, empreinte fausse refusée sans fichier partiel, audit, C3.

## Ce qui reste à prouver

- Sous Windows réel : temporaire remplacé par un lien physique, et nom retiré pendant le contrôle (#11), jonctions de `C:\Users`, noms courts 8.3, fichiers OneDrive à la demande, fichier
  ouvert par un autre processus, remplacement d'un fichier en lecture seule, 500 Mo dans les deux sens.
  La compilation Windows de ce code passe par la chaîne de construction (`agent-windows.yml`) : le cœur
  `rmm-agent` n'est pas vérifié par les étapes « Check Windows » (il tire `ring`).
