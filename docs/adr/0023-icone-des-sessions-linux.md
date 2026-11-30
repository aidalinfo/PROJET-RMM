# ADR 0023 — Icône des sessions sous Linux : StatusNotifierItem par `ksni`

- **Statut :** acceptée (vérifiée en CI ; **recette sur un bureau Linux réel à jouer**)
- **Date :** 30 novembre 2026
- **Tâche Sève :** `t_mx3ptipoz4yy`
- **Liens :** ADR 0021 (icône macOS, mêmes décisions d'architecture), maquette « Barre système »
  (1d menu Linux, 1e états de l'icône, 2e récapitulatif) ; non-objectif N1 (pas de « Demander de
  l'aide »)

## Contexte

L'utilisateur d'un poste Linux doit voir, comme sous macOS, qu'un technicien a ouvert une session
sur son poste (terminal en root, prise en main X11, transfert de fichiers), avec son adresse et
depuis quand, et pouvoir y mettre fin. Le protocole service ⇄ assistant, le contenu affiché
(`rmm_desktop::tray`) et la supervision (`rmm_agent::tray`) sont déjà communs aux trois systèmes :
il reste à choisir comment Linux affiche une icône.

## Options

| Option | Verdict |
|---|---|
| Zone de notification XEmbed (`_NET_SYSTEM_TRAY`) | Écartée : X11 seulement, absente de GNOME depuis la version 3.26 et de Wayland. |
| **StatusNotifierItem** + `com.canonical.dbusmenu` sur le bus de session (retenue) | Standard freedesktop de fait : KDE Plasma, XFCE, Cinnamon, MATE, Budgie, LXQt l'affichent nativement ; GNOME par l'extension AppIndicator, **installée et active par défaut sous Ubuntu**. Marche sous X11 comme sous Wayland. |
| — implémentée sur `zbus` à la main | Écartée : plusieurs centaines de lignes pour `dbusmenu` (mise en page, révisions, événements). |
| — par la caisse **`ksni` 0.3.8** (retenue) | Rust pur sur `zbus` 5 (aucune bibliothèque C, aucun GTK) ; licence **Unlicense** (domaine public, compatible AGPL) ; maintenue (version de 2026) ; API bloquante (son propre fil). Ajoute `zbus` et ses dépendances au verrou ; audit RustSec dans la gate. |

Une fenêtre « flyout » à la manière de macOS ou Windows est impossible de façon portable : le
panneau rend lui-même le menu (maquette 1d : « pas de popover HTML possible partout »).

## Décision

1. Assistant `rmm-agent tray-helper` (`crates/agent-linux/src/tray/`), lancé par le service
   (`crates/agent/src/linux_tray.rs`) sous le compte de l'utilisateur de la session **graphique**
   active de `seat0` (X11 ou Wayland ; une console texte n'a pas d'icône), avec l'environnement de
   sa session (`DBUS_SESSION_BUS_ADDRESS`, `LANG`…), comme l'assistant de bureau.
2. Icône en **pixmap ARGB32 dessinée en Rust** (bouée claire cerclée de sombre, lisible sur un
   panneau clair comme sombre ; 16, 22, 32 et 48 points), pas un nom d'icône de thème : la pastille
   est maîtrisée. Pastille **orange** (terminal, fichiers) ou **rouge** (prise en main, prioritaire),
   icône à moitié transparente hors ligne ; infobulle d'après `view::icon`.
3. Menu (un clic gauche l'ouvre aussi) : titre et « 2 actives », une ligne par session (type,
   technicien, durée à la minute, « invisible à l'écran » pour un terminal ou un transfert) suivie
   de « Terminer », « Tout terminer » dès deux sessions, poste, adresse et connexion. Republié toutes
   les 30 s pour que les durées avancent.
4. Fin d'une prise en main ou d'un terminal (jamais d'un transfert) : récapitulatif par
   `notify-send` s'il est installé (arguments, jamais d'interpréteur de commandes), sinon rien.
5. Pas de bus de session ou pas d'hôte StatusNotifier : l'assistant s'arrête avec l'erreur, la
   supervision commune relance avec un délai croissant (5 s à 5 min). L'hôte qui disparaît en cours
   de route (GNOME relancé) ne tue pas l'assistant : l'icône revient avec lui.

## Vérification

- **En CI (`seve test`)** : menu (vide, plusieurs sessions, « Tout terminer », hors ligne), durées,
  langue d'après l'environnement, icône (taille, transparence, pastilles), arguments du
  récapitulatif, demandes écrites (« Terminer », « Tout terminer »), lecture des états, arrêt
  explicite sans bus de session, ligne de commande `tray-helper`, session non graphique sans icône.
- **Non vérifié en CI** : l'affichage réel par un panneau (aucun bureau sur les runners).

## Ce qui reste à prouver

Recette au § 4 de `docs/exploitation/agent-linux.md` (« Icône des sessions ») : Ubuntu GNOME
(extension AppIndicator), KDE Plasma, Wayland et X11.

## Limites

- GNOME sans l'extension AppIndicator (Fedora, Debian GNOME par défaut) : pas d'icône ; le journal
  du service le dit (« icône des sessions indisponible »). Installer `gnome-shell-extension-appindicator`.
- Pas de fenêtre de récapitulatif : une notification du bureau, si `notify-send` est présent.
