# ADR 0020 — Prise en main des smartphones : Android en assistance accompagnée, iOS en vue seule à part

- **Statut** : **accepté** par le commanditaire le 01/12/2026, **option B** (Android seul), avec
  distribution par **APK servi par le serveur du produit** (voir « Décision du commanditaire »).
  Cet ADR **rouvre le non-objectif N8** (CDC §2.2) pour Android seulement. Le test réel sur
  téléphones n'a pas été joué avant l'acceptation : il devient un critère du lot 13.
- **Date** : 2026-11-30 (proposé), 2026-12-01 (accepté)
- **Lot** : **lot 13 — Agent Android** (CDC §6.2), placé **après le bureau distant macOS** (ordre de
  travail N10 : Windows, Linux, macOS, puis mobile).
- **Liens** : bureau distant Windows (ADR 0006), X11 (ADR 0010), macOS (ADR 0019) ; signature des
  binaires (lot 8, ADR 0017) ; cloisonnement (ADR 0004, test C3).

## Question

Peut-on, depuis la console, **voir et piloter l'écran d'un smartphone** d'un client, comme on le
fait pour un poste Windows, Linux ou macOS ? Si oui, sur quel système, avec quelles limites, et à
quel coût pour le produit ?

## Contexte

- N8 a été posé parce que le besoin du MSP porte sur des parcs Windows. La demande actuelle vient de
  l'usage : des utilisateurs du parc appellent aussi pour leur téléphone professionnel.
- L'agent actuel est un **service système** (SYSTEM sous Windows, root sous Linux et macOS) écrit en
  Rust, qui ouvre un WebSocket TLS 1.3 vers la passerelle (`crates/protocol/src/lib.rs`) et un second
  vers le relais pour les flux interactifs. Le bureau distant transporte des tuiles JPEG
  (`rmm-desktop`) ou une vidéo, et des entrées souris et clavier (`DesktopControl`,
  `crates/protocol/src/desktop.rs`).
- Un smartphone n'offre **rien de cela** : pas de service privilégié, pas de shell, pas
  d'installation silencieuse de paquets. Ce qui suit est donc un **produit différent**, pas un
  portage de l'agent.

## Ce que les systèmes permettent (relevés du 30/11/2026)

### iOS / iPadOS : voir oui, piloter non

1. **Aucune API publique ne permet à une application tierce d'injecter des touchers ou des touches**
   dans le système ou dans une autre application. Le bac à sable d'iOS l'interdit ; les API privées
   qui le feraient sont refusées par la revue de l'App Store ou exigent un appareil débridé.
2. **La prise de contrôle existe, mais Apple se la réserve.** Depuis iOS 18, FaceTime permet de
   demander le contrôle de l'écran partagé par l'interlocuteur (« SharePlay remote control »,
   support.apple.com, guide de l'iPhone, « Request or give remote control in a FaceTime call »).
   C'est une fonction de FaceTime, entre comptes Apple, qu'aucune application tierce ne peut
   appeler. Cela montre que la limite est une **règle de la plateforme**, pas une limite technique.
3. **Ce qu'un tiers peut faire : diffuser l'écran.** ReplayKit (*Broadcast Upload Extension*) capte
   tout l'écran, mais l'utilisateur doit lancer la diffusion **lui-même à chaque session** (Centre de
   contrôle ou sélecteur dans l'app). L'extension a un plafond mémoire serré, **50 Mo** selon les
   forums développeurs Apple et la documentation d'éditeurs (Twilio, Zego), sans page Apple qui le
   confirme : sur iPad, il faut réduire l'image et encoder en H.264 matériel pour tenir.
4. **Le MDM Apple ne débloque rien.** La liste des commandes MDM ne contient de commande de bureau à
   distance que pour macOS (*Enable Remote Desktop*). Pour iOS, la commande la plus proche est
   *Request Mirroring* (recopie AirPlay, avec l'accord de l'utilisateur) : une vue, pas un contrôle.
5. **Constat chez les éditeurs** : TeamViewer documente qu'iOS ne permet pas la prise de contrôle et
   propose seulement le partage d'écran avec annotations (« Visual Guidance »).
6. **Distribution** : App Store (ou TestFlight) sous un compte Apple Developer Program, 99 $ par an
   (CDC §814, relevé du 26/11/2026), avec la revue d'Apple.

### Android : voir et piloter, avec l'accord de l'utilisateur à chaque session

1. **Capture** : `MediaProjection`. Le guide officiel (developer.android.com, « Media projection »)
   impose un **consentement avant chaque session** (une session = un `createVirtualDisplay()`), avec
   un jeton à usage unique. Depuis Android 14, la capture tourne dans un service de premier plan de
   type `mediaProjection` (notification visible).
2. **Entrées** : un `AccessibilityService` peut simuler des gestes (`dispatchGesture` : toucher,
   glisser, appui long) et des actions globales (`performGlobalAction` : Retour, Accueil, Applications
   récentes, volet des notifications). Il n'existe pas d'injection clavier générale : la saisie de
   texte passe par le champ qui a le focus.
3. **Installation hors store (Android 13+)** : les « paramètres restreints » empêchent d'activer le
   service d'accessibilité d'une application installée depuis un fichier APK, tant que l'utilisateur
   ne l'a pas autorisé à la main (fiche de l'application → menu → « Autoriser les paramètres
   restreints »). Les installations par un store (API d'installation par session) n'y sont pas
   soumises.
4. **Google Play** : une application qui utilise l'API d'accessibilité sans être un outil pour
   personnes handicapées doit afficher une **divulgation explicite**, recueillir le consentement et
   remplir une **déclaration dans la Play Console**. Google la refuse ou l'accepte après examen.
   Aucun texte officiel ne traite le cas de la prise en main à distance : **l'acceptation n'est pas
   garantie**. Il faut la tester par une vraie soumission.
5. **Accès sans présence de l'utilisateur** : impossible en usage normal, puisque le consentement de
   `MediaProjection` est demandé à chaque session. Seuls certains constructeurs (SDK propriétaires)
   ou un appareil en mode *device owner* changent la donne : hors périmètre.

## Ce que cela change pour le produit

- **Assistance accompagnée seulement.** Le mode de consentement du groupe (`ask`, `notify`, `none`,
  ADR 0006) est **remplacé par celui du système** : sur un téléphone, c'est toujours `ask`, et
  l'utilisateur doit être devant l'appareil. La console doit le dire au lieu de proposer `none`.
- **Fonctions réduites.** Ni commande, ni terminal, ni paquets, ni journaux d'événements, ni
  Windows Update. L'inventaire se limite à ce que l'application peut lire (modèle, version d'Android,
  batterie, stockage). Capacités annoncées : `desktop` et un inventaire réduit.
- **Pas de service résident privilégié.** L'application se connecte quand l'utilisateur l'ouvre (ou
  sur une notification), pas en permanence : la machine apparaît hors ligne le reste du temps.

## Options

| Option | Verdict |
|---|---|
| **A. Statu quo (N8 maintenu)** | Coût nul. Les demandes sur téléphone restent traitées par d'autres moyens (FaceTime entre utilisateurs, outil tiers). |
| **B. Android seul, assistance accompagnée** (recommandée si N8 est rouvert) | Vue et contrôle réels. Application Android dédiée, consentement à chaque session, distribution par APK signé, Google Play en option après déclaration. |
| **C. B + iOS en vue seule** (ReplayKit) | Le technicien voit l'écran et guide à la voix (pointeur ou annotations éventuellement). Il faut une application Swift en plus, une extension sous le plafond mémoire, un compte Apple Developer et la revue de l'App Store. **À décider séparément**, une fois B en service : la valeur d'une vue sans contrôle n'est pas démontrée. |
| **D. iOS piloté par un accessoire matériel** (souris Bluetooth émulée + AssistiveTouch) | **Écarté** : il faut un boîtier près du téléphone, c'est fragile et ça ne fonctionne pas à distance. |
| **E. Intégrer un produit tiers** | **Écarté** : contraire au produit libre et autonome (O2, O3, N7) et sans gain sur iOS. |

## Esquisse technique de l'option B (à confirmer par le test réel)

- **Application** : interface Kotlin (consentement, enrôlement, service de premier plan) et **cœur en
  Rust** (O4) chargé par JNI : `rmm-protocol` (poignée de main signée, enveloppes, canaux du relais),
  tuiles JPEG de `rmm-desktop`. Les trames et la sécurité de la connexion restent **celles des
  autres agents**, déjà testées. À vérifier : le NDK Android dans l'image de construction (les
  runners ne téléchargent rien).
- **Enrôlement** : la console affiche un QR code qui contient l'URL du serveur et un jeton
  d'enrôlement à usage unique et à courte durée (comme les jetons actuels). Le jeton n'apparaît ni
  dans le code ni dans une ligne de commande (S11).
- **Protocole** :
  - `OsFamily` et `AgentCapability` n'ont pas de variante de repli (`#[serde(other)]`), à la
    différence de `DisplayFailure` (ADR 0019). Ajouter `Android` **n'est pas un ajout compatible**
    pour un serveur plus ancien. Il faut donc d'abord livrer un serveur qui tolère un agent plus
    récent, puis seulement l'agent Android. *Retenu à la réalisation (01/12/2026)* : pas de variante
    `Unknown` dans `OsFamily`, qui obligerait chaque requête et la base à traiter une famille
    inconnue. La passerelle **refuse explicitement** (`unsupported_version`) une annonce qu'elle ne
    sait pas lire, au lieu de couper sans motif ; les **capacités inconnues sont ignorées** à la
    lecture.
  - Entrées : toucher et glisser se déduisent des événements souris existants. Retour, Accueil et
    Applications récentes n'ont pas de touche équivalente : il faut un contrôle nouveau (ajout
    compatible).
- **Cloisonnement (C3)** : un téléphone est une ligne de `machines` de son organisation, donc pas de
  nouveau type de ressource. Toute table nouvelle (codes d'enrôlement par QR, sessions mobiles)
  **entre dans le test C3 dans le même lot**, faute de quoi le lot est bloqué.
- **Signature (lot 8)** : Android exige un APK signé, même avec une clé auto-signée. La clé est un
  secret de livraison (`RMM_ANDROID_SIGNING_*`, sur le modèle de `RMM_MACOS_SIGNING_*`). Sans ce
  secret, la construction reste verte et produit un APK de débogage.
- **Étude préalable (N2, CDC §4.2)** : RustDesk a un client Android qui utilise la même combinaison
  (`MediaProjection` + service d'accessibilité). Avant d'écrire du code, une note
  `docs/reference/` en documente le mécanisme avec ses sources `fichier:ligne`, relevées dans l'arbre
  de RustDesk et non supposées. On n'en reprend aucun code.

## Test réel (préalable à l'acceptation, non joué)

Prototype sur au moins **deux téléphones réels** (un Pixel sous la dernière version d'Android, un
Samsung sous One UI), installé par APK :

1. Parcours complet : enrôlement par QR, consentement `MediaProjection`, activation du service
   d'accessibilité **avec le blocage des paramètres restreints** (temps et nombre d'écrans relevés,
   pour juger si un utilisateur non technicien y arrive au téléphone).
2. Injection : toucher, glisser, appui long, Retour, Accueil, Récents, saisie dans un champ.
3. Mesures : images par seconde, latence ressentie, CPU et batterie sur 15 minutes de session.
4. Écran verrouillé, appel entrant, mise en veille : comportement de la capture et du service.
5. Une **soumission réelle sur Google Play** (piste de test interne) avec la déclaration
   d'accessibilité, pour connaître la réponse de Google au lieu de la supposer.

L'ADR passe à « accepté » si les points 1 à 4 sont concluants. Le point 5 décide seulement du canal
de distribution.

### Premier essai sur émulateur (30/11/2026)

Prototype jetable `prototypes/android-spike/` (Java, sans Gradle, sans le protocole du produit),
joué sur un émulateur Android 15 (API 35, arm64). Le détail des résultats est dans son README. Ce
qui en ressort pour la décision :

- **La faisabilité est confirmée** : capture de l'écran entier, toucher, balayage, appui long,
  Retour, Accueil et texte du champ actif fonctionnent depuis un navigateur.
- **Le parcours de l'utilisateur est le vrai risque.** Installé depuis le gestionnaire de fichiers,
  l'APK passe par trois obstacles : autoriser les applis inconnues pour la source, l'invite de Play
  Protect, puis le **refus de l'accessibilité** (« App was denied access »), levé seulement par
  fiche de l'app → ⋮ → « Allow restricted settings ». Installé par `adb`, rien de tout cela.
- Le dialogue de capture propose **une seule application par défaut** : l'utilisateur doit choisir
  « Entire screen », ou l'application doit l'imposer (`MediaProjectionConfig`, à essayer).
- Cadence de 6 à 12 images/s avec un encodage JPEG logiciel ; les mesures de CPU et de batterie
  n'ont de valeur que sur un téléphone réel.

Les points 1 à 5 restent à jouer sur Pixel et Samsung réels.

### Parcours de la maquette sur émulateur (01/12/2026)

Le parcours de la maquette « Agent Android » (Claude Design, projet
`e6b058eb-9d51-4d21-aa27-926b8e0a04e7`, écrans 3a à 3f) a été repris dans le même prototype, puis
joué sur le même émulateur, avec un code de verrouillage. Ce qui en ressort pour la décision :

- **Un seul composant résident suffit** : le service d'accessibilité reçoit la demande avant toute
  capture, sans notification de premier plan. Il lance l'écran de demande depuis l'arrière-plan
  (journal système : `BAL_ALLOW_PERMISSION`) et affiche la bordure, la bulle et le point de toucher
  sans la permission « affichage par-dessus » (`TYPE_ACCESSIBILITY_OVERLAY`). La ligne
  « Affichage par-dessus » de la maquette ne correspond donc à aucune autorisation réelle.
- **La demande passe l'écran verrouillé** : elle allume l'écran et s'affiche par-dessus. « Autoriser »
  fait saisir le code de déverrouillage, puis le dialogue de capture s'ouvre. Pendant le
  déverrouillage, le technicien ne voit qu'un écran noir : le clavier du code est protégé.
- **`MediaProjectionConfig.createConfigForDefaultDisplay()` impose l'écran entier** (API 34+) :
  le choix « Une seule appli » est grisé (« RMM spike has disabled this option »). L'aide contextuelle
  de 3d se pose bien sous le dialogue système ; il ne reste qu'à faire toucher « Démarrer ».
- **La session survit au verrouillage.** Le technicien voit alors l'écran verrouillé, avec ses
  notifications et l'adresse du compte Google. Le produit doit choisir : couper la session au
  verrouillage, ou la mettre en pause.
- **Les superpositions sont capturées** : le technicien voit la bordure et la bulle dans son flux.
- **Pas de code de session** (3b) : le téléphone enrôlé est relié au relais, la demande du
  technicien lui parvient sans code.
- La maquette suppose des données que le prototype n'a pas : organisation, code d'enrôlement,
  enregistrement de la session, actions nommées dans le récapitulatif. Le prototype les remplace par
  des valeurs réelles (modèle, batterie, stockage, réseau, correctif de sécurité, gestes comptés), ou
  par la mention « Prototype · non enrôlé ».

Rien de cela ne remplace l'essai sur téléphones réels (points 1 à 5).

## Décision proposée

1. Rouvrir N8 **pour Android seulement**, en assistance accompagnée (option B), sur décision explicite
   du commanditaire.
2. iOS : le contrôle est **impossible** pour une application tierce (règle d'Apple). La vue seule
   (option C) fera l'objet d'une décision distincte, après la mise en service de B.
3. Une fois l'ADR accepté, et pas avant : modifier le CDC (N8 au §2.2, liste des exclusions,
   historique des modifications) et ouvrir le lot.

## Décision du commanditaire (01/12/2026)

1. **N8 est rouvert pour Android**, en assistance accompagnée (option B). iOS reste hors périmètre ;
   la vue seule (option C) reste une décision distincte.
2. **Le téléphone est un agent comme les autres** : il est enrôlé dans une organisation, relié en
   permanence au relais, et géré depuis la console (fiche, inventaire, prise en main, mises à jour
   de l'agent). Pas de code de session à saisir : la console sait à quel appareil parler.
3. **Distribution : APK servi par le serveur du produit**, sans Google Play. Conséquences acceptées :
   - première installation par fichier : applis inconnues, Play Protect, puis « Allow restricted
     settings » avant l'accessibilité (relevé sur émulateur, à mesurer sur téléphones réels) ;
   - **mise à jour poussée par la console**, mais installée par `PackageInstaller` : Android demande
     une confirmation à l'utilisateur. Si l'agent devient l'installateur de référence après sa
     première mise à jour, Android 12+ permet peut-être les suivantes sans confirmation
     (`setRequireUserAction`). Un test réel doit le confirmer ; tant qu'il n'est pas joué, la console
     affiche une mise à jour « en attente de l'utilisateur » ;
   - **une seule clé de signature, stable**, pour toute la vie du produit : Android refuse une mise à
     jour signée par une autre clé. Un APK signé par la clé de débogage ne peut donc pas être mis à
     jour par un APK de production ; la construction sans secret reste verte, mais l'APK n'est pas
     publié par le serveur.
4. Le test réel (points 1 à 4 ci-dessus) devient un **critère d'acceptation du lot 13** : aucun APK
   n'est publié par le serveur tant qu'il n'est pas joué. Le point 5 (Google Play) est sans objet
   *(revu le 03/12/2026 : Google Play devient une seconde voie, voir « Seconde voie : Google Play »)*.
   *Décision du commanditaire du 2 décembre 2026* : l'APK de production est publiable sans attendre
   l'essai sur Pixel (Samsung Galaxy Tab A8 validée le 01/12/2026) ; voir ADR 0027, point 1.

## Agent Android, construction (lot 13 étape 5, 01/12/2026)

- **Code** : cœur Rust `crates/agent-android` (`cdylib`, chargé par JNI) au-dessus de `rmm-agent`
  (même poignée de main, même certificat épinglé, même relais, tuiles JPEG de `rmm-desktop`) ;
  application **Java sans Gradle** dans `android/` (et non sous `crates/`, pour ne pas relancer la CI
  Rust à chaque retouche d'écran). Pas de Kotlin : le prototype validé était en Java, et aapt2, javac
  et d8 suffisent. Tout le Rust, pont JNI compris, se teste sous Linux.
- **Nom de paquet** : irréversible, comme la clé ; `fr.aidalinfo.rmm.agent` à l'origine, remplacé le
  03/12/2026 par `fr.pulsemyit.rmm` (section « Nom de paquet et clé enregistrés chez Google »).
- **Clé de l'agent** : fichier du répertoire privé de l'application (isolé par UID, chiffré au repos),
  pas l'Android Keystore, qui ne garde pas de clé Ed25519 utilisable par le cœur.
- **Liaison** : service de premier plan `specialUse` permanent, `mediaProjection` ajouté seulement
  pendant une capture acceptée ; relance au démarrage et après mise à jour (`MY_PACKAGE_REPLACED`).
- **Consentement** : toujours demandé, quel que soit le mode du groupe ; refus `consent_denied`, sans
  réponse en 30 s `consent_timeout` ; « Voir seulement » possible ; pause signalée (`control_paused`).
  Accessibilité absente : la session garde la main, l'agent l'annonce (`control_available`) et le
  technicien peut faire afficher l'écran d'activation (`request_accessibility`) ; un agent ou un
  navigateur antérieurs ignorent ces messages (`docs/exploitation/agent-android.md` § 5.1).
- **Mise à jour** : APK vérifié comme un binaire d'agent (certificat épinglé, taille, SHA-256), puis
  signataire et version vérifiés par Java, installé par `PackageInstaller` avec
  `USER_ACTION_REQUIRED` ; `awaiting_user`, puis `rejected` si l'utilisateur refuse.
- **Construction** : `build/agent-android/Dockerfile` (JDK 17, build-tools 34, plateforme 34, NDK r28c,
  cargo-ndk ; archives vérifiées par SHA-256), workflow `agent-android.yml` à la demande. Secrets
  `RMM_ANDROID_SIGNING_KEYSTORE` et `RMM_ANDROID_SIGNING_PASSWORD` ; sans eux, APK de débogage à clé
  jetable, nommé `-debug-NON-PUBLIABLE`, `publishable: false`. Doc : `docs/exploitation/agent-android.md`.
- **Reste ouvert** : ~~lecture du QR par la caméra de l'application~~ (livrée, ADR 0028),
  publication de l'APK par le serveur (après le test réel), test réel Pixel et Samsung. La demande
  d'aide est livrée (section suivante).

## Enrôlement par QR code et téléchargement de l'APK (réalisation, 01/12/2026)

**Contenu du QR code d'enrôlement**, lu par l'agent Android (contrat entre la console et l'agent) :

```
rmm-enroll:v1?url=<URL>&fp=<EMPREINTE>&token=<JETON>
```

- `rmm-enroll:v1` : schéma et version du format ; un agent refuse une autre version.
- `url` : URL WebSocket du plan agent, `/agent` compris (`wss://agents.exemple.fr/agent`), encodée
  par `encodeURIComponent`. Toujours `wss://`.
- `fp` : empreinte SHA-256 du certificat de la passerelle, **64 caractères hexadécimaux minuscules,
  sans `:`**, épinglée par l'agent (S3) comme `--pin` sur les autres systèmes.
- `token` : jeton d'enrôlement de groupe (`rmm_enr_…`), le même mécanisme que pour les autres
  systèmes (usages et durée limités), encodé par `encodeURIComponent`.

Pour le lire, l'agent peut remplacer `rmm-enroll:v1` par une URL quelconque et lire les paramètres de
requête. La console ne montre ce QR code que si l'URL du plan agent et l'empreinte sont connues, une
seule fois, comme le jeton (`apps/console/app/utils/install-command.ts`,
`buildAndroidEnrollmentUri`).

**Téléchargement de l'APK sans compte.** Le téléphone n'a ni session de la console ni agent quand il
télécharge l'application : qui peut enrôler (`manage_enrollment`) crée un lien à durée limitée
(24 heures par défaut, 7 jours au plus) sur la dernière version Android publiée,
`POST /api/v1/agent-releases/{id}/download-links` (audit `agent_release.link`). Le lien,
`https://<console>/api/v1/agent-downloads/rmm_apk_<256 bits en base64url>`, est affiché en QR code
à côté du QR code d'enrôlement ; il sert l'APK (`application/vnd.android.package-archive`) sans jeton
de la console et hors liste d'IP de l'organisation (le téléphone n'est pas sur le réseau des
techniciens) : son secret est la seule autorisation. La base n'en garde que l'empreinte
(table `agent_download_links`, cloisonnée par organisation et couverte par le test C3) ; chaque
téléchargement est audité dans l'organisation du lien, avec l'adresse du téléphone. Un lien inconnu,
expiré ou d'une version retirée donne `404`. Seul un APK Android se télécharge ainsi ; les
installeurs des autres systèmes restent téléchargés par la console. Le secret étant dans l'URL, il
peut apparaître dans le journal d'un proxy inverse : c'est le prix d'un lien ouvert par l'appareil
photo, borné par sa durée et par ce qu'il sert (un fichier public du produit).

**Plafond et révocation du lien (#59, décision du commanditaire du 07/12/2026).** Un lien sert au plus
`max_downloads` téléchargements (10 par défaut, 100 au plus, migration 0026) : au-delà, `404`, et
l'audit `agent_release.download` est donc borné par lien. Il se révoque
(`POST /api/v1/agent-download-links/{id}/revoke`, `manage_enrollment`, audit
`agent_release.link_revoke`) et ne sert alors plus rien. La console ne crée le lien que sur demande
(bouton « Créer le lien de téléchargement »), plus à chaque ouverture du panneau, et propose de le
révoquer. Les liens expirés depuis plus que la rétention du journal sont purgés avec elle.

## Demande d'aide de l'utilisateur (réalisation, 01/12/2026)

L'utilisateur du téléphone demande de l'aide depuis l'accueil (3b, texte facultatif) ou par « Pas
encore » à la fin d'une session (3f). Un **signal**, pas un ticket (N-objectifs du CDC) :

- **Protocole** (`crates/protocol/src/help.rs`) : message spontané de l'agent
  `{"type": "help_request", "requested_at": "<RFC 3339>", "origin": "home" | "session_end", "message"?: "…"}`,
  texte de 500 octets au plus, sans caractère de contrôle autre que le saut de ligne (vérifié par
  l'agent et par la passerelle). Capacité annoncée `help_request`. Ajout compatible : un serveur
  antérieur lit le message comme `Unknown` et l'ignore, la session continue ; une origine future est
  lue `other`.
- **Agent** : hors connexion, rien n'est mis en file (la file de l'agent ne partirait qu'à la
  connexion suivante) ; l'application dit que la demande n'est pas partie et pourquoi (`offline`,
  `not_running`). Sinon : « Demande envoyée à votre technicien ».
- **Serveur** : table `machine_help_requests` (migration 0020, cloisonnée par organisation, test C3).
  Une seule demande **ouverte** par machine (index unique partiel) : une répétition pendant qu'elle
  l'est ne crée rien. La date retenue est celle de réception. Audit `machine.help_request` et
  `machine.help_request_close`. Elle se clôt depuis la console (`POST /machines/{id}/help-request/close`,
  capacité `remote_control`), à l'ouverture d'une prise en main sur la machine (motif `session`), et au
  retrait ou au transfert de la machine.
- **Console** : bandeau « Demande d'aide il y a N min » sur la fiche (origine, message, « Prendre la
  main », « Clore »), pastille et filtre « Demandes d'aide » dans la liste (`GET /machines?help_requested=true`),
  compteur sur l'entrée « Appareils » du menu (relu chaque minute : pas de notification poussée).

## Recette sur Galaxy Tab A8 : saisie, touches et paramètres restreints (02/12/2026)

Recette du 02/12/2026 sur une Samsung Galaxy Tab A8 (SM-X200, Android 14 / API 34, One UI 6), agent
0.6.0, session de prise en main ouverte par un agent IA (outils MCP `desktop_*`, ADR 0022).

- **Texte et touches de l'agent IA** : `desktop_type` ne tapait rien, `desktop_key esc` n'agissait
  pas. Cause : le serveur traduisait texte et touches en codes de touches physiques (`key`, selon la
  disposition du poste), que l'agent Android ignore (il n'a pas de clavier à rejouer). Correction :
  pour une machine Android, le serveur envoie le texte d'un bloc (`type_text`, sans disposition) et
  une touche sous sa forme mobile : `esc`/`back` → Retour, `home`/`win` → Accueil, `recents`,
  `notifications` (`mobile_action`) ; `enter`, `backspace`, `delete`, `tab` et flèches restent des
  `key`, que l'agent rejoue désormais dans le champ actif (il traduit aussi une touche Échap reçue en
  Retour). Le reste (combinaisons, touches de fonction) est refusé avec la liste des touches
  possibles. Aucun message nouveau dans le protocole.
- **Saisie dans le champ actif** : le champ focalisé est cherché dans toutes les fenêtres (clavier
  affiché, la fenêtre active peut être celle du clavier) et modifié par `ACTION_SET_TEXT`, dont le
  système dit s'il l'a appliqué ; l'IME d'accessibilité (Android 13+) ne sert plus qu'en repli :
  `commitText` ne renvoie rien et ne permet pas de savoir si le texte est arrivé.
- **Paramètres restreints sans menu ⋮** : AppOps `ACCESS_RESTRICTED_SETTINGS` à `ignore` (refus déjà
  vu, détection correcte), dialogue « Paramètre restreint » affiché, mais la fiche de l'application
  (Paramètres en deux volets) n'a **aucun menu ⋮**, et la recherche des Paramètres ne trouve pas
  l'option. La fiche indique « Appli. téléch. depuis myIT Agent » : l'application s'est installée
  elle-même lors de sa mise à jour (`PackageInstaller`). Pistes **non vérifiées** : l'auto-installation
  par `PackageInstaller`, ou l'affichage en deux volets de One UI sur tablette, qui masquerait l'entrée.
  Seul déblocage trouvé, par le technicien, appareil branché en USB (débogage USB activé) :
  `adb shell cmd appops set fr.pulsemyit.rmm ACCESS_RESTRICTED_SETTINGS allow`. **Repasser l'opération à `ignore` coupe le service
  d'accessibilité déjà actif** (constaté). L'application, la page publique de téléchargement et la
  documentation utilisateur le disent désormais.

## Nom de paquet et clé enregistrés chez Google (03/12/2026)

Android impose désormais aux applications installées hors Play Store, sur les appareils certifiés,
un nom de paquet inscrit par un développeur vérifié, avec l'empreinte de la clé qui les signe. Le
commanditaire a inscrit **`fr.pulsemyit.rmm`** (application « Pulse RMM ») avec une nouvelle clé de
production, `pulse-rmm-release.jks` (alias `pulse-rmm`) ; Google a validé l'inscription le 03/12/2026.

- **Décision du commanditaire** : l'APK prend ce nom de paquet et cette clé. L'ancien couple
  (`fr.aidalinfo.rmm.agent`, clé « CN=myIT Agent » d'empreinte `6cd65f33…`) est abandonné.
- **Conséquence** : Android voit une autre application. Un appareil relié avec l'ancienne la
  désinstalle, installe la nouvelle et se relie de nouveau ; la console le voit comme un nouvel
  agent. La mise à jour poussée ne peut pas faire ce passage.
- **Code** : classes Java dans `fr.pulsemyit.rmm`, fonctions JNI `Java_fr_pulsemyit_rmm_Native_*`,
  empreinte attendue dans `build/agent-android/signing-cert.sha256`, secrets
  `RMM_ANDROID_SIGNING_*` redéposés avec le nouveau magasin (`docs/exploitation/agent-android.md` § 4).

## Clé de production RSA (décision du commanditaire, 04/12/2026)

**Contexte** : la clé du 03/12/2026 (`pulse-rmm-release.jks`, empreinte `d7896837…`) est une clé
**EC P-384**. Play App Signing ne l'a pas acceptée : deux imports PEPK conformes (bon certificat,
commande de Google) se sont soldés par « Une erreur inattendue s'est produite », et l'aide de la Play
Console décrit l'import PEPK pour une clé RSA d'au moins 2048 bits. Les essais de `pepk.sh` sans
secrets passaient, car leurs clés jetables étaient RSA.

**Options** : garder pour Google Play la clé générée par Google (plus de bascule APK ⇄ Play Store,
contraire au point 1 de la section suivante) ; **remplacer la clé de production par une clé RSA**
(une seule clé pour les deux voies, au prix d'un nouveau changement de clé).

**Décision** : nouvelle clé de production **RSA 4096** (`SHA256withRSA`, 10 000 jours), même magasin
`pulse-rmm-release.jks`, même alias `pulse-rmm`, empreinte
`96fb938932026eaa767ce4f8348d5bac59e107e0b711fa81ac434b729636605e`. L'ancienne est gardée hors
ligne, abandonnée.

**Conséquences** : `fr.pulsemyit.rmm` est réinscrit chez Google avec la nouvelle empreinte ; secrets
`RMM_ANDROID_SIGNING_*` redéposés (version 3) ; un téléphone qui a l'APK signé par la clé EC le
désinstalle (`adb uninstall fr.pulsemyit.rmm`), installe le nouveau et se relie de nouveau. La
section « Nom de paquet et clé enregistrés chez Google » reste vraie pour le nom de paquet ; pour la
clé, c'est celle-ci qui vaut.

## Seconde voie : Google Play (décision du commanditaire, 03/12/2026)

**Question** : publier aussi l'agent sur Google Play ? **Décision** : « Oui, en plus de l'APK ». La
voie « serveur » (APK servi par le produit, mises à jour poussées par la console, point 3 ci-dessus et
ADR 0027) est **gardée telle quelle** ; une version Google Play s'y **ajoute**. Cela revient sur « Le
point 5 (Google Play) est sans objet ». Comptes, fiche, politique de confidentialité, « Sécurité des
données » et classification relèvent du commanditaire.

**Options écartées** : remplacer l'APK par Google Play (perd les parcs sans compte Google et la mise
à jour par la console) ; une seule application pour les deux voies avec auto-mise à jour (refusée par
la politique « Device and Network Abuse » : une application de Google Play ne se met pas à jour
elle-même et ne doit pas demander `REQUEST_INSTALL_PACKAGES` pour cela) ; un autre nom de paquet pour
Google Play (deux applications, deux enrôlements, pas de passage de l'une à l'autre).

**Réalisation** (`docs/exploitation/agent-android.md` § 8) :

1. **Même application, deux constructions** : même nom de paquet, **même clé** (Play App Signing en
   « utiliser ma clé existante », PEPK), même versionCode. `android/build.sh` prend
   `DISTRIBUTION=server|play` ; la voie Play retire du manifeste `REQUEST_INSTALL_PACKAGES` et
   `InstallReceiver`, masque la ligne « Mises à jour » de l'écran 3a, et le cœur n'annonce pas
   `self_update` et refuse `UpdateAgent`.
2. **Protocole inchangé** : l'absence de `self_update` suffit (même cas que l'agent Windows hors
   service). Le serveur classe `unsupported` à la création d'une campagne toute machine dont les
   capacités connues n'incluent pas `self_update` (changement de comportement aussi pour l'agent
   Windows hors service, qui recevait un ordre voué à l'échec). Machine jamais connectée : visée.
3. **AAB** sans Gradle : aapt2 `--proto-format`, bundletool 1.18.3 `build-bundle` (bibliothèques
   compressées et extraites, comme dans l'APK), signature jarsigner ; contrôlé par `bundletool
   validate` et par l'APK universel qu'en tire `build-apks`. En artefact du run seulement.
4. **targetSdk 34 → 36**, pour les deux voies (exigence de Google Play depuis le 31/08/2026) :
   affichage bord à bord sur Android 15+ (marges des barres système sur chaque écran) et retour
   prédictif (`OnBackInvokedCallback` pour le refus de l'écran de demande). L'APK servi par le
   serveur change donc aussi de comportement sur Android 15 et 16.
5. **Avertissement visible** (politique AccessibilityService) dans les deux voies : usage, actions,
   données, accord explicite (« Accepter et ouvrir le réglage » / « Refuser ») avant tout envoi vers
   le réglage, par l'écran unique `AccessibilityActivity`.

**Test réel** : la construction prouve l'AAB (validation bundletool, signataire, manifeste sans
auto-mise à jour, APK universel à deux ABI). Restent au commanditaire : le téléversement sur la piste
de test interne, le rapport de pré-lancement, l'examen de la déclaration d'accessibilité par Google
(**l'acceptation n'est pas garantie**, point 4 des constats), la vidéo de démonstration ; et, sur
téléphone, l'affichage bord à bord et le Retour sur Android 15/16.

## Verrouillage en session et signal sans accessibilité (décision du commanditaire, 07/12/2026)

Deux points laissés ouverts par le parcours sur émulateur (01/12/2026), relevés par l'audit de
sécurité du 04/12/2026 (issues #86 et #87).

1. **Le verrouillage coupe la session.** Le choix « couper ou mettre en pause » est tranché : couper.
   Pendant la capture, l'application écoute l'extinction de l'écran (`ACTION_SCREEN_OFF`, et l'écran
   déjà éteint au démarrage de la capture) : le cœur passe la session en « verrouillée » (plus aucun
   geste admis, la reprise de la pause ne rend pas la main), arrête la chaîne de capture et la jambe
   du relais, puis Java arrête la projection sans attendre Android. Le récapitulatif dit « fin au
   verrouillage du téléphone ». Pour reprendre, le technicien refait une demande et l'utilisateur
   redonne son accord : l'assistance reste accompagnée, rien n'est vu ni rejoué sur un téléphone
   laissé verrouillé. Le verrouillage pendant le déverrouillage demandé par l'écran 3c (avant la
   capture) n'est pas une fin. La pause n'a pas été retenue : elle aurait gardé une session ouverte
   sur un téléphone sans surveillance, et demandé une seconde pause qui coupe aussi les images.
2. **Signal de session sans accessibilité.** La bordure et la bulle (3e) sont des superpositions du
   service d'accessibilité : sans lui (vue seule, refus, service coupé en cours de session), elles
   n'existent pas. L'application publie alors une **notification de session persistante sur un canal
   de haute importance** (bandeau), avec le nom du technicien et « Arrêter » ; elle est republiée si
   le service s'arrête en session et retirée quand la bordure et la bulle reviennent ou à la fin. La
   notification discrète du service de premier plan et l'indicateur de diffusion d'Android restent.

**Test réel** : tests du cœur sous Linux (machine à états, plateforme, garde-fous sur les sources
Java) ; recette sur téléphone réel à faire (verrouillage par le bouton marche et par délai, avec et
sans accessibilité, Android 14 et 15/16).

## Sources (relevées le 30/11/2026)

- Android : developer.android.com/media/grow/media-projection ;
  developer.android.com/guide/components/fg-service-types ;
  support.google.com/googleplay/android-developer/answer/10964491 (API d'accessibilité) ; paramètres
  restreints d'Android 13 : esper.io, « Android 13 sideloading restriction », et
  9to5google.com/2022/05/06/android-13-sideloaded-accessibility.
- iOS : support.apple.com/guide/iphone/iph5d70f34a3 (contrôle à distance dans FaceTime, iOS 18) ;
  developer.apple.com/documentation/devicemanagement/commands-and-queries et
  enable-remote-desktop-command (MDM) ; forums développeurs Apple, fils 651367 et 689128 (plafond
  mémoire des extensions de diffusion) ; teamviewer.com, « Share the screen on your iPad/iPhone ».
