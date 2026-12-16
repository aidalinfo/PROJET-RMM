# ADR 0033 — Assistant de bureau macOS : démon authentifié et hardened runtime

- **Statut** : accepté (décision du 16/12/2026 sur la spec de l'issue #52, par Moussi sur délégation
  de Killian) ; **à recetter sur un Mac réel avant toute release des agents** (§ « Recette »).
- **Date** : 2026-12-16
- **Issue** : #52 ; suite : #189 (`menubar-helper`, binaire non signé) ; Linux : #60.
- **Révise** : ADR 0017 (« sans hardened runtime ») et ADR 0019 (assistant relié par des tubes).

## Question

Sous macOS, le binaire de l'agent porte les autorisations TCC (enregistrement de l'écran,
accessibilité, accès complet au disque recommandé). Il reste exécutable par le compte de
l'utilisateur, par conception : l'assistant de bureau (`rmm-agent desktop-helper`) tourne sous ce
compte (ADR 0019). Deux voies, indépendantes, permettraient à un programme de ce compte d'emprunter
ces autorisations sans le consentement ni l'audit qui sont côté démon :

- **A** : lancer lui-même `desktop-helper` (rien ne vérifie l'appelant) ;
- **B** : faire charger son code dans le binaire signé (`DYLD_INSERT_LIBRARIES`), la signature
  n'ayant pas le *hardened runtime*. B vaut pour toute sous-commande, et contournerait une garde
  écrite dans le code : corriger A sans B ne ferme pas la faille.

## Options

**A. Authentifier le démon avant tout appel TCC.**

| Option | Retenue ? | Pourquoi |
|---|---|---|
| Contrôle du PID ou de l'uid du parent | non | le parent se choisit (LaunchAgent, `exec`) ; ce n'est pas une authentification |
| Défi-réponse avec un secret lisible par root seul | non | l'assistant tourne sous le compte de l'utilisateur : il ne peut pas lire le secret pour vérifier la réponse |
| **A1. Paire de sockets Unix** (`socketpair`) en entrée et sortie standard, pair root exigé | **oui** | le noyau fixe les identifiants du pair à la création de la paire ; un processus de l'utilisateur ne peut pas en obtenir une dont le pair est root ; `sudo` transmet les descripteurs 0 à 2 comme les tubes d'aujourd'hui ; aucun fichier, aucun nonce, la seule autre extrémité est au démon |
| A2. Socket nommée dans un répertoire root, `getpeereid` + nonce de session | repli | si la recette montre que xnu ne renseigne pas les identifiants du pair d'une paire de sockets ; demande en plus de lier la connexion à l'assistant lancé |

**B. Signature.**

| Option | Retenue ? | Pourquoi |
|---|---|---|
| **B1. Drapeau `runtime` posé par `sign.sh`, exigé par `verify.sh`** | **oui** | `DYLD_*` ignorées, seules les bibliothèques signées par Apple ou par nous se chargent ; l'agent ne charge que des frameworks de `/System/Library/Frameworks` ; l'exigence désignée ne change pas |
| B2. Drapeau derrière un réglage, désactivé par défaut | non | la faille resterait ouverte jusqu'à l'activation |

## Décision

1. **A1.** Le démon relie l'assistant par une paire de sockets Unix
   (`crates/agent/src/desktop_helper.rs`, `Transport::SocketPair`) : une extrémité devient l'entrée
   **et** la sortie standard de l'assistant. À la fin de la session, le démon ferme le sens
   démon → assistant (`shutdown`, `close_controls`) : la sortie, lue par un autre fil, tient la même
   socket ouverte, et l'assistant doit lire une fin de flux pour relâcher les entrées et sortir.
2. **Avant toute autre chose**, l'assistant (`crates/agent-macos/src/desktop/helper.rs`,
   `run_helper_with`) vérifie que ses descripteurs 0 et 1 sont des sockets Unix dont le pair a
   l'uid 0 (`crates/agent-macos/src/desktop/peer.rs` : `getpeereid` sous macOS, `SO_PEERCRED`
   sous Linux pour les tests). Sinon, il rend compte `failed` (« lancé hors du démon de
   l'agent ») et s'arrête **sans rien charger de TCC**, sans capturer ni injecter.
3. **B1.** `build/agent-macos/sign.sh` signe avec `--code-signature-flags runtime` (rcodesign
   0.29.0) ; `build/agent-macos/verify.sh` refuse un binaire dont un répertoire de code (principal
   ou alternatif, de chaque tranche) n'a pas ce drapeau. Testé par `build/agent-macos/tests/ci.sh`
   (job `agent-build-scripts`).
4. Linux garde ses tubes (`Transport::Pipes`) : durcissement suivi par #60.

**Cas résiduel, sans portée.** Un appelant qui relierait les descripteurs 0 et 1 à un service root
tiers (connexion à une socket nommée) passerait la garde, mais l'assistant ne parlerait alors qu'à ce
service, pas à l'appelant.

**Hors périmètre** (#189) : `menubar-helper` (même entrée sans contrôle, sans accès à l'écran ni aux
entrées) ; drapeau `runtime` sur le binaire non signé (signature ad hoc, construction sans secrets).

## Conséquences

- **Parc** : le démon et l'assistant sont le même binaire, mis à jour ensemble. Seule fenêtre mixte :
  un ancien démon pas encore redémarré qui lance le nouveau binaire avec des tubes. L'assistant
  refuse alors (`failed`, « lancé hors du démon »), et tout redevient normal au redémarrage du
  service, qui suit la mise à jour.
- **Protocole agent ⇄ serveur et serveur** : inchangés.
- **Release** : touche `crates/agent*`, donc tag `v*`, publication des binaires et campagne de
  mise à jour macOS, à la main de Killian, **après la recette ci-dessous**.

## Recette (Mac réel, agent signé par le certificat interne, compte standard)

Fiche détaillée : `docs/exploitation/agent-macos.md` § 10.4. Points décisifs :

1. Bureau distant nominal, consentement accordé puis refusé : la paire de sockets passe `sudo` et
   `launchctl asuser`, xnu renseigne le pair (sinon A2).
2. Autorisations TCC **conservées** après la mise à jour vers le binaire `runtime`, et frameworks
   chargés (capture, entrées, presse-papiers).
3. `desktop-helper` lancé par un LaunchAgent de l'utilisateur : arrêt avant toute capture.
4. `DYLD_INSERT_LIBRARIES` ignoré.
5. Verrouillage et changement rapide d'utilisateur : la session se ferme, plus de processus
   `desktop-helper`.
