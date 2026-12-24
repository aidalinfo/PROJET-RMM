# ADR 0024 — Icône des sessions sous Windows : zone de notification, flyout GDI, notifications

- **Statut** : accepté (logique testée en CI ; clippy MSVC x86_64 et ARM64 ; **recette visuelle faite
  sur la VM Windows 11 ARM64 du poste de développement** le 30/11/2026, voir « Vérification »)
- **Date** : 2026-11-30
- **Liens** : ADR 0021 (macOS), ADR 0023 (Linux), maquette « Barre système » (1c, 1e, 2b, 2e)

## Question

Montrer à l'utilisateur d'un PC Windows les sessions de techniciens en cours (prise en main,
terminal, transfert), avec le technicien et la durée, et lui permettre d'y mettre fin, alors que
l'agent est un service `SYSTEM` de la session 0, qui ne peut rien afficher.

## Décision

Même architecture que macOS et Linux : supervision commune (`rmm_agent::tray`), protocole par lignes
JSON (`rmm_desktop::tray`), un **assistant dans la session de l'utilisateur**.

- **Lancement** : `rmm-agent.exe tray-helper` (ce même binaire), par `CreateProcessAsUserW` avec le
  **jeton de l'utilisateur** de la session interactive (`WTSQueryUserToken`), son bloc
  d'environnement, sur `winsta0\default`, sans fenêtre de console, avec ses trois tubes standard
  hérités (sous le verrou des lancements de l'agent : aucun lancement concurrent n'hérite de ses
  tubes). Jamais en `SYSTEM` dans la session de l'utilisateur, contrairement à l'assistant de
  bureau : une interface `SYSTEM` serait une surface d'élévation, et l'icône doit appartenir à
  l'explorateur de l'utilisateur. Clé de session : le SID de l'utilisateur.
- **Icône** (`Shell_NotifyIconW`, version 4) : bouée monochrome dessinée en Rust (sombre ou blanche
  selon `SystemUsesLightTheme`), pastille **orange** (session sans écran) ou **rouge** (écran vu),
  40 % d'opacité hors ligne ; infobulle. `TaskbarCreated` (explorateur redémarré) → icône reposée ;
  `WM_SETTINGCHANGE` → icône redessinée (thème).
- **Flyout (1c)** au clic gauche ou au clavier (`NIN_SELECT`, `NIN_KEYSELECT` ; pas `WM_LBUTTONUP`,
  que la version 4 envoie aussi : le flyout s'ouvrait et se refermait), fenêtre surgissante au
  premier plan, coins arrondis de Windows 11 (`DWMWA_WINDOW_CORNER_PREFERENCE`), ombre
  (`CS_DROPSHADOW`), **dessinée en GDI** d'après une liste de dessin calculée sans Windows
  (`layout.rs`, testée) : en-tête, une ligne par session (pictogramme Segoe Fluent Icons, rouge pour
  une prise en main ; type ; technicien et durée en minutes ; « Arrêter »), pied (poste, adresse,
  connexion ; « Tout arrêter » à partir de deux sessions). Palettes claire et sombre
  (`AppsUseLightTheme`), DPI par moniteur. Placé au-dessus de la barre des tâches, près de l'icône,
  dans la zone de travail de son moniteur ; caché à la perte du focus ; durées rafraîchies toutes les
  10 s.
- **Menu du clic droit** : « Ouvrir », « Tout arrêter » (grisé sans session). Pas de « Quitter » :
  l'utilisateur ne peut pas masquer qu'un technicien est connecté.
- **Notifications** (bulles de la zone de notification, affichées comme notifications Windows) :
  début d'une prise en main (2b, « … voit et contrôle votre écran ») ou d'un terminal (« … exécute des
  commandes en arrière-plan. Votre écran n'est pas visible. »), fin d'une prise en main ou d'un
  terminal (2e, type, technicien, durée). Un transfert ne s'annonce pas.
- **Langue** : `GetUserDefaultUILanguage` (français, sinon anglais).

Écarté, comme sous macOS : enregistrement de session (CDC R2), « Demander de l'aide » (N1),
« Suspendre », « Masquer mon écran », « Message », droits administrateur (2d), consentement dans le
flyout (2a). Le récapitulatif 2e est une notification Windows plutôt qu'un flyout (usage du système).

## Vérification

- **CI** : contenu du flyout (lignes, textes FR/EN, « Tout arrêter », hors ligne, durées), mise en
  page (hauteurs, zones cliquables par session, rien ne dépasse), icône (anneau, centre vide,
  pastilles, estompage, tailles), langue, notifications de début et de fin, ligne de commande
  `tray-helper` ; clippy `-D warnings` pour `x86_64-pc-windows-msvc` et `aarch64-pc-windows-msvc`.
- **Construction** : image `build/agent-windows` (cargo-xwin), binaire ARM64 sans CRT redistribuable.
- **Recette sur VM Windows 11 Pro ARM64 (fr-FR)**, assistant nourri de deux sessions factices :
  icône avec pastille rouge dans la zone de notification, infobulle « Assistance à distance : un
  technicien voit votre écran », notification « Terminal ouvert », flyout conforme à 1c (ouvert à la
  souris et au clavier Win+B / Entrée), clic sur « Arrêter » → demande `end_session` de la bonne
  session sur la sortie standard.
- **Reste à recetter** : le lancement réel par le service (`CreateProcessAsUserW` depuis la session
  0), la fin d'une vraie session et sa notification, le changement d'utilisateur, une session de
  bureau à distance (RDP), le mode sombre, un écran à 150 %.

## Procédure de recette

1. Agent de la tâche installé et en ligne ; une session ouverte sur le PC.
2. Dans la zone de notification (éventuellement sous ^, à épingler dans Paramètres → Personnalisation
   → Barre des tâches) : la bouée. Clic : « Aucune session de technicien sur ce PC », « Autres actions à
   distance non affichées ici. », pied avec le poste.
3. Console : ouvrir un terminal → pastille orange, notification « Terminal ouvert », ligne
   « Terminal — technicien · à l'instant » ; « Arrêter » → le terminal se ferme, notification
   « Session terminée », audit `terminal.close` « fin côté agent : fermée par l'utilisateur du poste ».
4. Prise en main → pastille rouge, notification « Prise en main démarrée » ; deux sessions →
   « Tout arrêter ».
5. Couper le réseau → icône estompée, pied « hors ligne ».
6. Mode sombre, mise à l'échelle 150 %, redémarrage de l'explorateur, changement d'utilisateur.

Aperçu sans service : `(type etat.json & ping -n 900 127.0.0.1 >nul) | rmm-agent.exe tray-helper`
dans la session de l'utilisateur, `etat.json` contenant une ligne d'état
(`{"sessions":[…],"connected":true,"device":{…}}`).
