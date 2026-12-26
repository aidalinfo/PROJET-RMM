# Recette du lot 4 — bureau distant Windows

Procédure exacte des vérifications **réelles** du lot 4 (CDC §6.2, critères 1 à 8 ; P2, P3), à jouer
sur la VM Windows 11 ARM64 puis sur une **machine x86_64 réelle** (cible n°1 ; les mesures de latence
et de charge ne valent que là). Les tests automatisés couvrent le reste (ADR 0006, « Vérification »).

## Préparation

- Serveur : pile `deploy/compose` à jour (relais, API, console du lot 4).
- Agent : `rmm-agent.exe` (x86_64 et aarch64) d'un run `agent-windows.yml` de `main`, lancé à la demande
  (`seve ci dispatch agent-windows.yml`), installé comme au lot 0. Journal de l'assistant : `C:\ProgramData\rmm\logs\desktop-helper.log` ; du service :
  `agent.log`.
- Poste x86_64 : **1920×1080**, si possible deux écrans (critère 5), carte graphique avec encodeur
  matériel (Intel, NVIDIA ou AMD) ; réseau local filaire avec le serveur et le navigateur.
- Navigateur du technicien : Chrome ou Edge récent (WebCodecs), sur une IP **listée** pour
  l'organisation ; une seconde machine (ou un second profil) pour le second technicien.
- Ctrl+Alt+Suppr : stratégie `SoftwareSASGeneration` = 1 (`HKLM\SOFTWARE\Microsoft\Windows\
  CurrentVersion\Policies\System`, ou GPO « Désactiver ou activer la séquence d'attention sécurisée
  logicielle » = Services).
- Noter pour chaque essai : date, commit, cible, encodeur affiché dans la barre de la visionneuse.

## Critères

| # | Vérification | Attendu |
|---|---|---|
| 1 | Ouvrir l'onglet **Bureau** de la machine (groupe en `none`), « Prendre la main ». Mesurer la latence (méthodes A **et** B ci-dessous) en 1920×1080, qualité « Équilibrée ». | Image en moins de 3 s ; **latence perçue < 200 ms** (médiane B), consignée avec la valeur A. |
| 2 | Poste derrière un NAT (box ou NAT symétrique de VM), **aucun port entrant** : `netstat -ano` sur le poste pendant la session. | Session fonctionnelle ; seules des connexions **sortantes** de `rmm-agent.exe` (443/8443). |
| 3a | Pendant la session : lancer `regedit` (invite **UAC**), cliquer « Oui » au clavier et à la souris depuis la visionneuse. | La barre affiche « Bureau sécurisé » ; l'invite est visible et pilotable ; retour au bureau normal ensuite. |
| 3b | Verrouiller le poste (Win+L depuis la visionneuse), se reconnecter en tapant le mot de passe depuis la visionneuse (Ctrl+Alt+Suppr par le bouton si demandé). | Écran de verrouillage visible, mot de passe saisi, session rouverte, sans couper la prise en main. |
| P-Verr | **À essayer** sur un vrai Windows (#379), avec l'agent et le serveur à jour, le Bloc-notes ouvert. a) Verr. num éteint sur le poste, allumé chez le technicien : taper `789,` au pavé. b) L'inverse : pavé 4 puis 7. c) Appuyer sur Verr. num au clavier, retaper au pavé. d) Envoyer Verr. num par le menu « Clavier », retaper au pavé. e) Recommencer a) sur l'écran de connexion et sur une invite UAC. f) Depuis un Mac avec pavé. g) Si le journal porte « alignement abandonné » sur l'écran de connexion ou une invite UAC, revenir au bureau normal et recommencer a). | a) `789,` écrit (ou `789.` selon la disposition), rien de perdu. b) Le curseur se déplace (gauche, début de ligne). c) Le poste suit le technicien. d) Le poste garde l'état choisi. e) Idem a). f) Comportement inchangé. g) L'alignement reprend sur le bureau normal. Dans tous les cas, le voyant du poste ne clignote pas à chaque frappe, et le journal de l'agent ne porte pas « alignement abandonné » (sur un bureau sécurisé, le noter comme écart). |
| 3c | Fermer la session Windows (déconnexion) ; ouvrir une session de bureau sur l'**écran de connexion** ; se connecter depuis la visionneuse. | Écran de connexion capturé et pilotable (groupe en `prompt` : aucune question, personne n'est connecté). |
| 3d | Compte dont la session est restée ouverte en arrière-plan (Bureau à distance fermé sans déconnexion) : prendre la main sur l'écran de connexion, saisir son mot de passe (#357). En `notify`, puis en `prompt` (accepter, puis refuser). | La visionneuse dit que l'écran est passé à une autre session et se reconnecte seule une fois ; l'utilisateur est prévenu ou consulté **avant** toute image ; après un refus ou « Terminer », aucune reconnexion. |
| 4 | Un technicien ouvre la session ; noter « CPU de la capture » (barre) pendant 60 s avec une vidéo plein écran sur le poste. Un **second** technicien ouvre le bureau de la même machine (il **rejoint** : badge « Session partagée ») ; noter de nouveau 60 s. Contrôle croisé : gestionnaire des tâches du poste, processus `rmm-agent.exe` de l'assistant. | Les deux voient la même image ; charge CPU avec 2 spectateurs ≈ charge avec 1 (écart < 10 %) ; un seul processus `desktop-helper`. |
| 5 | Poste à deux écrans : liste « Écran affiché » ; choisir l'écran 2, puis « Tous les écrans » ; cliquer sur chaque écran. | Écran 2 affiché seul, puis les deux assemblés ; les clics tombent au bon endroit sur chaque écran. |
| 6 | Console → Audit : filtrer `desktop.`. | `desktop.open` (technicien, machine, IP, consentement), `desktop.join` par spectateur, `desktop.close` avec `duration_ms`, `opened_at`, `closed_at`. |
| 7 | Groupe en `prompt` : ouvrir → boîte « Assistance à distance » sur le poste ; répondre **Non** ; puis ne pas répondre 20 s ; puis **Oui**. Groupe en `notify` : message affiché, session ouverte. Groupe en `none` : rien d'affiché. | Non → fin « a refusé la prise en main » ; silence → « n'a pas répondu » ; Oui → session ; `notify` et `none` conformes. |
| 8 | Depuis une IP **non listée** (et avec un `X-Forwarded-For` forgé pointant une IP listée) : ouvrir la jambe spectateur (`GET /api/v1/desktop-sessions/{id}/viewer`). | Refus `403 ip_not_allowed` avant toute ouverture de WebSocket ; refus audité (`operator_ip.denied`). |
| P3 | Cinq sessions de bureau simultanées (cinq machines) depuis la même console. | Pas de dégradation perceptible ; noter la charge du serveur. |
| — | Presse-papiers : copier un texte sur le poste ; « Copier ici » dans la console. Copier un texte dans le navigateur ; « Envoyer le presse-papiers » ; coller sur le poste. | Texte identique dans les deux sens (accents compris). |
| — | Encodeurs : noter l'encodeur affiché (« H.264 matériel (…) », « H.264 logiciel », « Repli JPEG »). Sur une VM d'édition N sans Media Feature Pack, vérifier le repli JPEG. | L'encodeur affiché correspond à la machine ; le repli JPEG fonctionne. |

## Mesurer la latence

**A — mesure intégrée (aller et retour complet, horloge du navigateur seule).** La barre de la
visionneuse affiche « Latence N ms » : pour chaque entrée envoyée (mouvement de souris, touche), la
console note l'instant d'envoi ; l'agent inscrit dans l'en-tête de chaque image le numéro de la
dernière entrée **appliquée avant la capture** ; la console mesure jusqu'à l'**affichage** de la
première image qui la contient (médiane des 20 dernières). Cela couvre : réseau aller, injection,
capture, encodage, relais, réseau retour, décodage, affichage. Protocole : bouger la souris en continu
5 s au-dessus d'une zone qui change à son passage (bureau avec info-bulles, ou Paint en dessinant),
relever la valeur stable. Limite : une application qui redessine lentement n'est pas comptée (B la
couvre).

**B — mesure « verre à verre » (référence du critère 1).** Placer l'écran physique du poste et
l'écran du technicien côte à côte, filmer les deux au ralenti (240 images/s au moins). Sur le poste,
lancer un chronomètre au centième (page `https://` d'horloge ou `Horloge` de Windows) **plein
écran** : chaque image filmée montre l'heure du poste et l'heure affichée par la visionneuse ; la
différence est la latence d'affichage (capture → affichage). Pour la latence perçue d'une action,
filmer la main sur la souris du technicien et l'écran de la visionneuse, et compter les images entre
le début du geste et le premier mouvement à l'écran. Relever au moins 10 mesures, donner médiane et
maximum.

Consigner : cible, résolution, encodeur, qualité, débit et cadence affichés, A (médiane), B
(médiane, max), RTT affiché (« Aller-retour »).

## Résultats

À remplir par l'orchestrateur (une ligne par cible).

| Date | Cible | Encodeur | A (ms) | B médiane / max (ms) | CPU 1 → 2 spectateurs | 3a | 3b | 3c | 5 | 7 | 8 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 2026-11-27 | VM Windows 11 ARM64 | H.264 logiciel (« H264 Encoder MFT ») | non mesuré | non mesuré | non mesuré | non testé | partiel (voir ci-dessous) | non testé | non testé | `notify` seul | non testé |
| 2026-11-29 | VM KVM x86_64 (EPYC, `virtio-gpu` 1920×1080, sans GPU) | H.264 logiciel (« H264 Encoder MFT ») | 29 (réseau local), 65 (à distance), sans décodage ni affichage | non mesuré (pas d'écran physique) | 19,8 % → 19,0 % | OK | partiel (Ctrl+Alt+Suppr, pas de saisie du mot de passe) | partiel (écran de connexion capturé et pilotable, pas de connexion) | partiel (QXL : 2 écrans annoncés, écran 2 seul, assemblage 3840×1080 ; clics non vérifiés) | OK (`prompt` Non/silence/Oui, `notify`, `none`) | OK |
| | PC x86_64 physique (GPU, double écran) | | | | | | | | | | |

Détail de la ligne VM ARM64 : section suivante ; de la ligne x86_64 : [lot-x86_64-windows.md](lot-x86_64-windows.md#lot-4--bureau-distant).

## Résultats sur VM ARM64 (2026-11-27)

- **Poste** : VM Windows 11 Pro ARM64 build 26300, sous QEMU (HVF) sur Mac M5, écran 800×600, personne
  connecté (écran de verrouillage).
- **Agent** : `0b823ae` (`feat(agent-windows): capture, encodage et injection pour le bureau
  distant`), binaire aarch64 non signé, sha `923a0fae…`.
- **Serveur** : `bdb302c`, pile `deploy/compose` en mode local.
- **Client** : [`tools/recette/desk.mjs`](../../tools/recette/README.md#deskmjs--bureau-distant) à la
  place du navigateur (voir « Non vérifié »).

> Réserve : une VM **ARM** ne valide pas la cible n°1 `x86_64-pc-windows-msvc`. Toute la recette est à
> rejouer sur une machine x86_64 réelle, qui seule vaut pour la latence et la charge.

### Vérifié

| Vérification | Résultat |
|---|---|
| Ouverture de la session | **OK** — `201`, consentement `notify` du groupe (personne connecté) |
| Jambe agent du relais | **OK** — jointe en 1 s |
| Assistant de capture | **OK** — lancé dans la session console |
| Bureau sécurisé (Winlogon) | **OK** — suivi et annoncé (`desktop_changed: secure`) |
| Écrans | **OK** — 800×600 annoncés |
| Encodeur | **OK** — H.264 **logiciel** « H264 Encoder MFT » (la VM n'a pas d'encodeur matériel), annoncé comme tel |
| Image clé | **OK** — envoyée à l'arrivée de chaque spectateur, y compris quand un spectateur rejoint |
| Image reçue | **OK** — flux décodé par ffmpeg : c'est l'écran de verrouillage réel de la VM |
| **Injection sur le bureau sécurisé** (critère 3b, partiel) | **OK** — touche Espace injectée → l'écran de connexion du compte `rmmadmin` s'affiche. La suite (saisie du mot de passe, ouverture de session) n'a pas été jouée |
| Second spectateur (critère 4, partiel) | **OK** — la session est **rejointe** (`joined: true`) ; charge CPU non mesurée |
| Fermeture sans spectateur | **OK** — session fermée 60 s après le départ du dernier spectateur (`viewer_grace`) |

### Défauts trouvés

Numérotés dans cette recette ; sans rapport avec les décisions D1 et D2 du CDC (§14.2, ADR 0001 et 0002).

| Défaut | Constat | Cause | Suite |
|---|---|---|---|
| **D1 (recette lot 4)** — `ping` sans réponse | aucun `pong` ne revient : la mesure « Aller-retour » de la visionneuse ne s'affiche jamais | dans l'agent, `pipeline.rs` (`handle`) ignore `Ping` (`_ => {}`) et `helper.rs` le transmet à `capture_tx` | **corrigé (97e7cfe)**, peu après cette recette : `Pipeline::handle` répond `pong` aussitôt et l'assistant Windows renvoie cette réponse depuis le fil de capture. Tests : `un_ping_recoit_son_pong_aussitot_sans_attendre_d_image` (`crates/desktop`), `un_ping_recu_par_le_tube_revient_en_pong_sans_image` (`crates/agent-windows/src/desktop/route.rs` : trame du tube, aiguillage de l'assistant, `handle`), et le bout en bout `bureau_deux_spectateurs_…` (`crates/server/tests/terminal_e2e.rs`), dont le `pong` vient depuis `57963fd` de la vraie chaîne de capture et non d'un faux. **Non revérifié sur la VM** (l'agent installé pour cette recette est antérieur au correctif) |
| **D2 (recette lot 4)** — latence attribuée à la mauvaise entrée | `input_seq` est numéroté **par spectateur** (compteur du navigateur), mais l'agent ne renvoie qu'**un** « dernier appliqué » par session : avec deux spectateurs, la latence affichée par l'un peut correspondre à une entrée de l'autre | numérotation non rattachée à la jambe spectateur | **corrigé** en deux temps. 97e7cfe : chaque console part d'un numéro aléatoire et ne compte que l'écho d'un numéro qu'elle a envoyé (plus d'attribution à tort, mais un spectateur ne mesurait rien tant qu'un autre agissait, et chaque `pong` allait à tous). Puis `57963fd` : le **relais** renumérote entrées et `ping` par session, sous le verrou de leur mise en file vers l'agent, garde la correspondance par jambe, réécrit pour chaque spectateur la « dernière entrée appliquée » de l'en-tête des images avec **son** numéro, et ne rend un `pong` qu'au spectateur du `ping` (`crates/server-relay/src/numbering.rs`). L'agent n'est pas modifié : un agent déjà déployé fonctionne tel quel, aucun champ n'est ajouté. Tests : `crates/server-relay/src/numbering.rs`, `chaque_spectateur_de_bureau_ne_recoit_que_l_echo_de_ses_propres_numeros` (`crates/server-relay/src/tests.rs`), bout en bout à deux spectateurs aux numéros identiques (`terminal_e2e.rs`). **Non vérifié sur la VM** ni dans un navigateur réel |

Remarques (non bloquantes) :

- le curseur n'est **pas incrusté** dans l'image : sur un écran statique, des déplacements de souris ne
  produisent aucune nouvelle image ;
- à la fermeture par le client, le WebSocket se termine en **1006** : le serveur ne fait pas de
  fermeture propre.

### Non vérifié, et pourquoi

| Point | Raison |
|---|---|
| Consentement `prompt` / demande à l'utilisateur (critère 7) | personne n'était connecté sur la VM : il n'y avait personne à qui demander |
| Invite UAC (critère 3a) | non joué sur la VM |
| Ctrl+Alt+Suppr | non essayé ; `SoftwareSASGeneration` = 1 est posé sur la VM |
| Multi-écrans (critère 5) | la VM n'a qu'un écran |
| Presse-papiers vers le poste visible | non vérifié sur la VM |
| Latence (critère 1, méthodes A et B), charge CPU (critère 4), P3 | **machine x86_64 réelle exigée** (procédure ci-dessus) : une VM ARM sous QEMU sur Mac, sans encodeur matériel, ne donne pas de mesure représentative. L'« Aller-retour » n'a pas été revu affiché depuis la correction de D1 (agent de la VM antérieur au correctif) |
| Visionneuse dans un **navigateur réel** (WebCodecs) | le certificat interne de Caddy n'est pas approuvé sur le Mac : la visionneuse n'a pas été éprouvée, d'où le client `desk.mjs` |
| Critères 2 (NAT, aucun port entrant), 3c, 6 (audit), 8 (IP non listée) | non joués sur la VM |
