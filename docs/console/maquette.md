# Inventaire de la maquette de la console

Source : `maquette/Modernisation-MeshCentral.zip` → `myIT Prototype.dc.html` (226 Ko) et `support.js`,
export Claude Design du 26/11/2026. Les deux fichiers HTML de l'archive (`myIT Prototype.dc.html` et
`myIT Prototype (export).dc.html`) sont identiques octet pour octet. `support.js` est l'exécuteur du format
`x-dc` (composant React, gabarits `sc-if` / `sc-for`) : il ne porte aucun écran.

La maquette **fait foi pour l'interface** (CDC §6.2 lot 1, CLAUDE.md). Ce document en est la lecture
complète : il sert de spécification aux tâches qui construisent les écrans, et sa section « Écarts » est le
livrable du lot 1, critère 7 (« l'interface livrée est conforme à la maquette, ou tout écart est documenté
et validé »). Les écarts listés ici **attendent la validation du commanditaire**.

Pour lire la maquette : décompresser l'archive dans un dossier temporaire (jamais dans le dépôt) et ouvrir
`myIT Prototype.dc.html` dans un navigateur. Les propriétés du prototype (`direction`, `theme`,
`startScreen`) se règlent dans l'outil Claude Design ; dans un navigateur, l'écran de départ est la
connexion, et « Continuer » mène à l'écran de vérification en deux étapes puis à « Appareils ».

## 1. Jetons de design

La maquette définit ses couleurs en variables CSS posées sur `body`, par **direction** (`graphite`,
`papier`, `signal`) et par **thème** (`light`, `dark`). La direction est une **propriété du prototype**
(choix de l'outil de conception), pas un réglage offert à l'utilisateur : aucun écran ne permet d'en
changer. Le thème, lui, est un réglage utilisateur (bouton de l'en-tête, Paramètres › Profil ›
Préférences).

**Décision de la console :** direction `graphite` (la valeur par défaut du prototype), thèmes clair et
sombre. Les deux autres directions sont relevées ci-dessous pour mémoire.

### 1.1 Graphite (retenue)

| Jeton | Clair | Sombre |
|---|---|---|
| `--bg` | `oklch(0.975 0.003 260)` | `oklch(0.165 0.008 260)` |
| `--surface` | `#fff` | `oklch(0.2 0.009 260)` |
| `--surface-2` | `oklch(0.958 0.004 260)` | `oklch(0.24 0.01 260)` |
| `--border` | `oklch(0.915 0.005 260)` | `oklch(0.285 0.01 260)` |
| `--text` | `oklch(0.22 0.012 260)` | `oklch(0.95 0.005 260)` |
| `--text-2` | `oklch(0.47 0.012 260)` | `oklch(0.73 0.01 260)` |
| `--text-3` | `oklch(0.53 0.01 260)` | `oklch(0.63 0.01 260)` |
| `--accent` | `oklch(0.55 0.19 258)` | `oklch(0.7 0.15 258)` |
| `--accent-strong` | `oklch(0.5 0.19 258)` | `var(--accent)` |
| `--accent-ink` | `#fff` | `oklch(0.16 0.02 258)` |
| `--accent-soft` | `oklch(0.95 0.03 258)` | `oklch(0.3 0.06 258)` |
| `--side-bg` | `oklch(0.2 0.012 260)` | `oklch(0.14 0.008 260)` |
| `--side-text` | `oklch(0.96 0.004 260)` | (inchangé) |
| `--side-text-2` | `oklch(0.7 0.012 260)` | (inchangé) |
| `--side-active` | `oklch(0.28 0.014 260)` | `oklch(0.22 0.01 260)` |
| `--side-active-text` | `#fff` | (inchangé) |
| `--side-border` | `oklch(0.2 0.012 260)` | `oklch(0.24 0.01 260)` |
| `--ok` / `--ok-soft` | `oklch(0.52 0.13 150)` / `oklch(0.95 0.04 150)` | `oklch(0.76 0.15 150)` / `oklch(0.3 0.06 150)` |
| `--warn` / `--warn-soft` | `oklch(0.52 0.12 65)` / `oklch(0.95 0.05 80)` | `oklch(0.82 0.14 80)` / `oklch(0.32 0.06 80)` |
| `--err` / `--err-soft` | `oklch(0.53 0.19 25)` / `oklch(0.95 0.03 25)` | `oklch(0.72 0.17 25)` / `oklch(0.32 0.07 25)` |
| `--err-ink` | `#fff` | `oklch(0.16 0.02 258)` |
| `--term-bg` | `oklch(0.18 0.01 260)` | `oklch(0.12 0.006 260)` |
| `--shadow` | `0 1px 2px oklch(0 0 0 / .04), 0 4px 16px oklch(0 0 0 / .04)` | `none` |

La barre latérale est **sombre dans les deux thèmes** (graphite).

Écarts à la maquette pour le contraste WCAG AA (brandbook, issues #118, #119, #120, #126) : `--text-3` foncé
en clair et éclairci en sombre (4,5:1 au moins sur `--surface-2`) ; `--accent-strong` pour tout texte bleu
(`--accent` reste la couleur des fonds, bordures et anneaux, #156CDD) ; `--err-ink` pour le texte du bouton
danger (foncé en sombre) ; anneau de focus clavier `2px solid var(--accent)` sur les boutons, liens et
éléments focalisables. `tests/unit/theme-contrast.spec.ts` vérifie ces contrastes.

Typographie et géométrie graphite : police `Geist` (400, 500, 600, 700) pour le texte et les titres,
`Geist Mono` (400, 500) pour les valeurs techniques (IP, versions, compteurs, raccourcis) ; graisse des
titres 600, interlettrage `-0.025em` ; `h1` 28 px, `h2` 16 px ; texte courant 14 px, interligne 1,5, sur une
racine à 16 px ; hors titres, tailles prises dans l'échelle du brandbook (`text-caption` 11, `text-small` 12,
`text-ui` 13, `text-body` 14, `text-lead` 15, `text-read` 16, `text-section` 20 px) et largeurs de page dans
`max-w-form` (760), `max-w-read` (1 080), `max-w-page` (1 360 px), jetons de `main.css` (#122) ; un
formulaire qui contient le tableau des postes (nouveau déploiement, lanceur d'exécution, tâche planifiée,
mise à jour de l'agent) prend la largeur de lecture `max-w-read`, un formulaire simple reste en
`max-w-form` (#133, vérifié par `tests/unit/type-scale.spec.ts`) ;
rayon 12 px (`--radius`, cartes, boîtes de dialogue), petit rayon 8 px (`--radius-sm`, champs, boutons).
Icônes : **Material Symbols Rounded** (poids 400, tailles 16 à 20 px dans l'interface).

Mesures récurrentes : champ de formulaire 44 px (connexion) ou 40 px (application) ; bouton 38 px
(application) ou 44 px (connexion) ; anneau de focus `0 0 0 3px var(--accent-soft)` et bordure
`--accent` ; pastille d'état 24 px de haut, rayon 999 px, point de 6 px ; ligne de tableau 14 px de marge
verticale, 20 px horizontale ; contenu limité à 1360 px, marges 32 px / 40 px ; en-tête 64 px collant ;
barre latérale 248 px.

### 1.2 Papier (non retenue, pour mémoire)

`Instrument Sans` (texte), `Instrument Serif` (titres, graisse 400), `IBM Plex Mono` ; `h1` 40 px, `h2`
22 px ; rayons 16 / 10 px. Clair : `--bg oklch(0.972 0.01 80)`, `--surface oklch(0.993 0.004 80)`,
`--surface-2 oklch(0.948 0.012 78)`, `--border oklch(0.9 0.014 75)`, `--text oklch(0.25 0.02 55)`,
`--text-2 oklch(0.48 0.02 55)`, `--text-3 oklch(0.6 0.018 60)`, `--accent oklch(0.55 0.15 38)` (terre
cuite), `--accent-soft oklch(0.94 0.035 45)`, barre latérale **claire** (`--side-bg oklch(0.948 0.014
78)`, `--side-active oklch(0.905 0.022 70)`). Sombre : `--bg oklch(0.185 0.01 60)`, `--surface oklch(0.22
0.012 60)`, `--surface-2 oklch(0.26 0.013 60)`, `--border oklch(0.31 0.013 60)`, `--text oklch(0.94 0.012
80)`, `--accent oklch(0.72 0.13 45)`, `--side-bg oklch(0.16 0.01 60)`.

### 1.3 Signal (non retenue, pour mémoire)

`Schibsted Grotesk` (graisse des titres 700), `JetBrains Mono` ; `h1` 30 px ; rayons 6 / 4 px ; teinte
170 (vert d'eau), `--accent oklch(0.5 0.11 170)` en clair, `oklch(0.8 0.15 165)` en sombre ; barre
latérale blanche en clair ; aucune ombre.

## 2. Navigation et coque

### 2.1 Barre latérale (248 px, fond `--side-bg`)

- Logo : carré accent 32 px avec l'icône `hub`, nom « myIT », sous-titre « par Pulse myIT ».
- Navigation principale (icône, libellé, compteur en mono à droite) : **Appareils** (`devices`, nombre
  d'appareils), **Événements** (`history`), **Utilisateurs** (`group`, nombre de comptes), **Serveur**
  (`dns`), **Paramètres** (`settings`). Élément actif : fond `--side-active`, texte blanc, graisse 600.
- Section « Groupes d'appareils » (titre en capitales 11 px, bouton `+` « Nouveau groupe ») : un élément par
  groupe avec `en ligne/total` en mono. Exemples : « Siège — Lyon », « Agence Paris », « Serveurs »,
  « Atelier production », « Client · Cabinet Morel », « Client · Boulangerie Lefèvre ».
- Pied : avatar (initiales sur `--accent-soft`), nom, rôle (« Administrateur ») ; clic → Paramètres ›
  Profil ; bouton `logout` « Se déconnecter ».
- **Aucun sélecteur d'organisation** (voir Écarts).

### 2.2 En-tête (64 px, collant)

- Fil d'Ariane à gauche (séparateur `chevron_right`, dernier élément en graisse 600).
- Bouton de recherche 340 px « Rechercher ou lancer une action » avec la touche `⌘K` : ouvre la palette.
- Bouton de thème (`dark_mode` / `light_mode`, « Changer de thème »).
- Cloche « Notifications » avec pastille rouge si non lu : panneau des alertes (« Tout marquer comme lu »,
  « Voir toutes les alertes »).

### 2.3 Palette de commandes (⌘K)

Boîte de 620 px : champ « Rechercher un appareil, un utilisateur, une action… », sections Navigation,
Actions (« Ajouter un appareil », « Inviter des utilisateurs », « Nouveau groupe d'appareils », « Changer
de thème », « Se déconnecter »), Récents, Appareils, Utilisateurs ; pied « ↑ ↓ naviguer · ↵ ouvrir · ⌘K
ouvrir ou fermer » ; état vide « Aucun résultat ».

### 2.4 Composants transverses

- **Boîte de dialogue** (largeur 440 à 660 px) : icône sur pastille, titre, description, champs (texte,
  zone de texte, liste, cases à cocher en liste, segments, puces d'adresses, code avec « Copier », note
  info/avertissement/danger, codes de secours, QR, progression, dépôt de fichiers, interrupteur,
  téléchargement, attente), pied avec note à gauche, « Annuler » et action principale (désactivée à 45 %
  d'opacité tant que le formulaire est invalide ; rouge si destructive).
- **Toast** en bas à droite (fond `--text`, texte `--bg`, icône `check_circle`), 2,6 s.
- **Tiroir** latéral droit de 480 px (fiche utilisateur).
- **Tableaux** : carte `--surface`, en-tête 12 px `--text-2`, lignes séparées par `--border`, survol
  `--surface-2`, case à cocher 18 px.

## 3. Écrans

Routes proposées en Nuxt (`app/pages`). « Lot » = lot du CDC (§6.2) que l'écran sert.

### 3.1 Connexion — `/login` · lot 1 (comptes locaux §12.2)

Deux colonnes (`auto-fit, minmax(420px, 1fr)`). Colonne gauche : logo « myIT · par Aidalinfo », bloc
central de 380 px, pied « myit.aidalinfo.fr · Version 1.1.38 ». Colonne droite (fond `--side-bg`) :
animation three.js (sphère de nœuds en ligne/alerte/hors ligne), pastille « myit.aidalinfo.fr · N agents
en ligne », accroche « Tous vos postes et serveurs, à distance. », sous-titre « Bureau à distance,
terminal, transfert de fichiers et inventaire depuis votre navigateur. », légende En ligne / Alerte / Hors
ligne.

- Titre « Connexion », sous-titre « Accédez à votre parc d'appareils. »
- Champs : « Adresse e-mail » (placeholder `prenom.nom@aidalinfo.fr`), « Mot de passe » avec le lien
  « Mot de passe oublié ? ».
- Bouton « Continuer ». Séparateur « ou ». Boutons « Se connecter avec une clé d'accès » (`passkey`) et
  « Microsoft Entra ID (SSO) » (`domain`).
- États d'erreur ou de chargement : **non représentés**.

### 3.2 Vérification en deux étapes — `/login/two-factor` · lot 1 (MFA §11.1)

Bouton « Retour », titre « Vérification en deux étapes », texte « Saisissez le code à 6 chiffres affiché
dans votre application d'authentification. », champ de 60 px en mono 28 px (`000000`), case « Faire
confiance à ce navigateur pendant 30 jours », bouton « Vérifier », lien « Utiliser un code de secours ».

### 3.3 Mot de passe oublié — `/forgot-password` · lot 1

« Retour », titre « Mot de passe oublié », texte « Saisissez votre adresse e-mail. Vous recevrez un lien
pour choisir un nouveau mot de passe. », champ « Adresse e-mail », bouton « Envoyer le lien ».

### 3.4 Vérifiez votre boîte mail — `/forgot-password/sent` · lot 1

Pastille `mark_email_read` (fond `--ok-soft`), titre « Vérifiez votre boîte mail », texte « Si un compte
existe pour cette adresse, un lien de réinitialisation valable 30 minutes vient d'être envoyé. », bouton
secondaire « Retour à la connexion ».

### 3.5 Appareils — `/devices` et `/devices?group=…` · lot 1 (inventaire, liste, recherche, filtres) et lot 0

- Titre « Appareils » (ou nom du groupe), sous-titre « N appareils répartis dans G groupes · M en ligne ».
- Actions : « Exporter » (CSV), « Ajouter un appareil » (boîte « Ajouter un appareil », lot 7).
- Filtres en segments avec compteurs : Tous, En ligne, Hors ligne, **Alertes** ; champ « Nom, IP,
  utilisateur, système » ; liste « Tous les groupes » ; bascule Liste / Grille.
- Barre de sélection : « N appareils sélectionnés », actions « Réveiller », « Redémarrer », « Exécuter un
  script », « Déplacer », « Désélectionner ».
- Colonnes : Appareil (icône par type, point d'état, nom, utilisateur), Groupe, Système, Adresse IP,
  Dernière activité, État (« En ligne », « Hors ligne », ou le libellé de l'alerte).
- Pagination 25 par page « 1–25 sur N appareils », « 1 / P ».
- États vides : « Aucun appareil ne correspond à ces filtres. » ; groupe vide : « Ce groupe est vide.
  Utilisez « Ajouter un appareil » pour installer un agent. ». Chargement : non représenté.
- Boîtes : « Ajouter un appareil » (système Windows/macOS/Linux, groupe de destination, téléchargement de
  l'agent, commande d'installation silencieuse avec clé, lien d'invitation, « Envoyer le lien par e-mail »),
  « Exécuter un script » (PowerShell/Bash, modèle, script, note « Exécuté avec les droits SYSTEM/root »,
  progression par appareil), « Déplacer vers un groupe », confirmation de redémarrage, « Nouveau groupe
  d'appareils » (type Interne/Client, nom, consentement, groupes d'utilisateurs ayant accès).

### 3.6 Détail d'un appareil — `/devices/[id]` · lots 1, 2, 4, 6

En-tête : icône, nom, pastille d'état, groupe, utilisateur, système, IP ; actions « Redémarrer » /
« Réveiller (Wake-on-LAN) », « Prendre la main », menu « Plus d'actions » (Exécuter un script, Déplacer
vers un groupe, Copier l'adresse IP, Exporter l'inventaire, Supprimer l'appareil). Onglets :

- **Général** (lot 1) : cartes Système (jauges Processeur, Mémoire, Disque C:, puis Système
  d'exploitation, Modèle, Processeur, N° de série), Réseau (IP locale, IP publique, MAC, passerelle,
  interface), Agent (version, connexion, groupe, identifiant), Étiquettes et notes, Activité récente
  (« Tout voir »).
- **Bureau** (lot 4) : barre (état « Connecté · 1920 × 1080 · 18 ms · 30 i/s », Ctrl+Alt+Suppr,
  Presse-papiers, Écran 1, Qualité auto, Enregistrer, Plein écran, « Déconnecter ») ; état hors session
  « Bureau de X » / « X est hors ligne », texte de consentement, « Se connecter » / « Réveiller ».
- **Terminal** (lot 2) : console PowerShell / bash, « Effacer », « Copier ».
- **Fichiers** (lot 6) : dossier parent, chemin, « Nouveau dossier », « Envoyer des fichiers », « Télécharger »,
  « Supprimer », colonnes Nom / Taille / Modifié le, état vide « Ce dossier est vide. ».
- **Événements** : journal d'audit de l'appareil (quand, catégorie, utilisateur). Ce n'est **pas** le
  journal d'événements Windows du lot 3.

### 3.7 Événements — `/events` · lot 1 (journal d'audit, S8)

Titre « Événements », sous-titre « Journal d'audit des 3 derniers jours », « Exporter en CSV » ; filtres
en pastilles Tout, Connexions, Sessions, Agents, Utilisateurs, Sécurité (avec compteurs) ; champ « Filtrer
par texte, utilisateur, appareil » ; regroupement par jour (« Aujourd'hui · jeudi 26 novembre ») ; ligne :
heure, icône, texte, utilisateur, lien vers l'appareil, catégorie. État vide « Aucun événement ne
correspond à ce filtre. ». Exemples d'entrées : « Invitation envoyée à … », « Droits modifiés pour le
groupe Support N1 », « Échec de connexion · mot de passe incorrect », « Double authentification
activée ».

### 3.8 Utilisateurs — `/users` · lot 1 (organisations et appartenances)

- Titre « Utilisateurs », sous-titre « N comptes · G groupes d'utilisateurs », bouton « Inviter des
  utilisateurs » (ou « Créer un groupe » sur l'onglet Groupes).
- Onglets **Utilisateurs** et **Groupes** (avec compteurs).
- Tableau : Utilisateur (avatar coloré, nom, e-mail), Rôle (pastille : Administrateur sur
  `--accent-soft`, Technicien, Lecture seule, Client sur `--warn-soft`), Groupes, Double authentification
  (« Activée » `verified_user` vert, « Non activée » `gpp_maybe` orange, « En attente » `schedule`),
  Dernière connexion (« Invitation envoyée » pour une invitation), menu `more_horiz`.
- Boîte « Inviter des utilisateurs » : « Chaque personne recevra un e-mail pour créer son compte myIT. »,
  puces « Adresses e-mail » (validation, « Séparez les adresses par une virgule ou appuyez sur Entrée. »,
  « Une ou plusieurs adresses sont invalides. »), « Rôle », « Groupes d'utilisateurs », « Message
  personnalisé (facultatif) », interrupteur « Exiger la double authentification », bouton « Envoyer
  l'invitation » / « Envoyer N invitations ». Toast « Invitation envoyée à … ».
- Tiroir « Fiche utilisateur » : avatar, nom, e-mail, statut (« Actif » / « Invitation en attente ») ;
  « Rôle et accès » (liste Rôle, groupes d'utilisateurs, groupes d'appareils accessibles) ; « Sécurité »
  (Double authentification, Clés d'accès, Dernière connexion, Membre depuis ; « Réinitialiser le mot de
  passe », « Réinitialiser la 2FA ») ; « Activité récente » ; pied « Désactiver le compte », « Annuler »,
  « Enregistrer ».
- Onglet Groupes : cartes (nom, description, avatars des membres, « Accès aux groupes d'appareils »,
  « Droits »), boîte « Nouveau groupe d'utilisateurs » (nom, description, membres, groupes d'appareils,
  droits).

### 3.9 Serveur — `/server` · lot 11 (observabilité)

**Livré** (écart E22) : réservé à l'administrateur de l'instance (entrée absente de la barre latérale pour
les autres), en lecture seule. Indicateurs (agents connectés, sessions actives, disponibilité, versions),
parc par système, ressources (machines en ligne, connexions à la base, double authentification, agents à
jour), services (base, relais, certificat TLS de la console, certificat du plan agent, sauvegarde, SMTP,
agents obsolètes, métriques, MCP, facturation) et versions de l'agent. Sources : `GET /api/v1/instance/status`
(rmm-server) et `GET /api/console/instance` (console : comptes, certificat public). Écartés : la courbe sur
24 heures, les ressources de l'hôte et le journal du serveur (N1 : historique et collecte restent à
Prometheus), « Sauvegarder maintenant » et « Rechercher des mises à jour » (gestes faits sur l'hôte, par
script).

Maquette d'origine :

Sous-titre « myit.aidalinfo.fr · Ubuntu 24.04 LTS · Node.js 22 » ; « Sauvegarder maintenant »,
« Rechercher des mises à jour » ; indicateurs Agents connectés, Sessions actives, Disponibilité, Version ;
courbe « Agents connectés · 24 dernières heures » ; « Ressources du serveur » ; « Services » (Base de
données **MongoDB 7.0**, Relais de connexion, Certificat TLS, Sauvegarde, Serveur SMTP, Agents
obsolètes) ; « Journal du serveur ».

### 3.10 Paramètres — `/settings/*` · lot 1

Sous-navigation à gauche en deux groupes :

- **Mon compte** : Profil (`/settings/profile`), Sécurité (`/settings/security`), Notifications
  (`/settings/notifications`).
- **Organisation** : Général (`/settings/organization`), Politiques de sécurité (`/settings/policies`),
  Rôles et permissions (`/settings/roles`), Intégrations (`/settings/integrations`).

Contenu :

- **Profil** : « Visible par les membres de l'organisation et dans les journaux d'audit. », photo
  (« Changer la photo », « Retirer »), Prénom, Nom, Adresse e-mail, Téléphone, Fonction ; section
  **Préférences** : Langue (Français / English), Fuseau horaire, Format de date, Thème (Clair / Sombre,
  « Également accessible depuis l'en-tête. ») ; « Annuler » / « Enregistrer les modifications ».
- **Sécurité** : Mot de passe (« Modifier » → boîte avec robustesse, confirmation, « Déconnecter mes
  autres sessions ») ; Double authentification (application d'authentification « Reconfigurer » → QR + clé
  + code à 6 chiffres ; codes de secours « Régénérer » → 10 codes, « Télécharger (.txt) ») ; Clés d'accès
  (ajout, retrait) ; Sessions actives (session actuelle, « Déconnecter », « Déconnecter les autres »).
- **Notifications** : matrice événement × canal (E-mail, Navigateur, Teams) : Serveur hors ligne, Espace
  disque faible, Antivirus désactivé, Échecs de connexion, Nouvel appareil, Rapport hebdomadaire.
- **Organisation › Général** : « Identité de l'organisation » (logo, Nom, Domaine principal, Adresse du
  portail, E-mail du support, Téléphone du support, Adresse postale) ; « Personnalisation de l'agent »
  (nom affiché, message de consentement, bandeau, icône dans la barre des tâches) ; « Données et
  propriété » (Exporter les données, Transférer la propriété, Supprimer l'organisation avec saisie du nom).
- **Politiques de sécurité** : 2FA obligatoire, longueur minimale du mot de passe, verrouillage après 5
  échecs, expiration de session, **« Restreindre par adresse IP »** (simple interrupteur) ; consentement
  obligatoire, enregistrement des sessions, déconnexion après inactivité ; conservation des journaux,
  transfert vers un SIEM.
- **Rôles et permissions** : matrice permission × rôle (Administrateur non modifiable, Technicien, Lecture
  seule, Client, rôles personnalisés via « Créer un rôle ») ; valeurs Autorisé / Avec consentement de
  l'utilisateur / Refusé ; permissions : Voir les appareils, Bureau à distance, Terminal, Fichiers,
  Exécuter des scripts, Réveiller et redémarrer, Gérer les appareils, Gérer les utilisateurs, Configurer
  le serveur. Valeurs par défaut du Technicien : bureau avec consentement, terminal, fichiers, scripts,
  alimentation ; **pas** de gestion des utilisateurs (S10).
- **Intégrations** : Microsoft Entra ID, Google Workspace, Serveur SMTP, Microsoft Teams, Webhook, Clés API.

## 4. Ce que livre le socle (tâche `console-socle`)

| Écran de la maquette | Route | Livré | Remarque |
|---|---|---|---|
| Connexion | `/login` | oui | sans clé d'accès ni SSO (voir Écarts) ; panneau droit statique |
| Vérification en deux étapes | `/login/two-factor` | oui | code TOTP, code de secours, « faire confiance 30 jours » |
| Mot de passe oublié | `/forgot-password` | oui | |
| Vérifiez votre boîte mail | `/forgot-password/sent` | oui | |
| Réinitialisation (absente) | `/reset-password` | ajout | même gabarit que « Mot de passe oublié » |
| Acceptation d'invitation (absente) | `/invitation/[id]` | ajout | même gabarit |
| Coque : barre latérale, en-tête, thème | toutes | oui | + sélecteur d'organisation et de langue (ajouts) |
| Utilisateurs (onglet Utilisateurs) | `/users` | oui | membres de l'organisation active, invitations, rôle, retrait |
| Fiche utilisateur (tiroir) | `/users` | partiel | rôle, statut, retrait ; groupes et activité : tâches suivantes |
| Paramètres › Profil › Préférences | `/settings/profile` | partiel | nom, langue, thème |
| Paramètres › Sécurité | `/settings/security` | partiel | mot de passe, 2FA, codes de secours |
| Paramètres › Organisation › Général | `/settings/organization` | partiel | nom de l'organisation, création, suppression |
| Recherche et palette ⌘K | — | non | écart E29 |
| Serveur | `/server` | partiel | administrateur de l'instance seulement, lecture seule ; écarts : E22 |

## 5. Écarts

Chaque écart est classé : **A** = la maquette contient ce que le CDC exclut ou ne prévoit pas ; **B** = le
CDC exige ce que la maquette ne montre pas ; **C** = la maquette et le CDC se contredisent. La colonne
« Traitement » dit ce que fait la console aujourd'hui ; tout est à valider par le commanditaire.

### 5.1 Organisations et rôles

| # | Type | Écart | Traitement |
|---|---|---|---|
| E1 | C | **Modèle mono-organisation.** La maquette montre une seule organisation (Aidalinfo) et range les clients en **groupes d'appareils** (« Client · Cabinet Morel ») ; le CDC fait de l'**organisation Better Auth** l'unité de cloisonnement, une par client (§7.5, §11.2). | Une organisation par client ; **sélecteur d'organisation ajouté** en tête de la barre latérale (nom, rôle, liste des organisations, « Nouvelle organisation »), dans le style de la maquette. |
| E2 | B | Aucun écran de **création d'organisation**. | Boîte « Nouvelle organisation » au style des boîtes de la maquette, depuis le sélecteur. |
| E3 | C | Rôles de la maquette : Administrateur, Technicien, Lecture seule, **Client**, plus des **rôles personnalisés** et des **groupes d'utilisateurs** ; rôles retenus : `owner`, `admin`, `technician`, `viewer`. | Rôles du CDC, libellés Propriétaire / Administrateur / Technicien / Lecture seule. Pas de rôle « Client » (le client a sa propre organisation), pas de rôle personnalisé, pas de groupe d'utilisateurs dans ce lot. La matrice « Rôles et permissions » et les droits par groupe d'appareils relèvent du modèle d'autorisation fin du service Rust (§4.6.2). |
| E4 | B | « Propriétaire » n'apparaît que dans « Transférer la propriété » ; la maquette n'a pas de rôle propriétaire dans le tableau. | Pastille « Propriétaire » dans le tableau des membres. |
| E5 | B | Pas de page d'**acceptation d'invitation** ni de **réinitialisation du mot de passe** (le lien du courriel doit mener quelque part). | Pages ajoutées au gabarit de la connexion. |
| E6 | A | Invitation : « Groupes d'utilisateurs », « Message personnalisé », « Exiger la double authentification » par invitation. | Non livrés : la 2FA obligatoire est une politique d'organisation (Politiques de sécurité), pas un attribut d'invitation. |
| E7 | A | Tiroir : « Désactiver le compte », « Réinitialiser le mot de passe / la 2FA » d'un autre utilisateur. | Ce sont des actions d'**administration d'instance** (plugin `admin`), pas d'organisation : un administrateur d'une organisation cliente ne doit pas désactiver un compte partagé avec une autre organisation. À trancher ; non livré. |

### 5.2 Connexion et comptes

| # | Type | Écart | Traitement |
|---|---|---|---|
| E8 | A | « Se connecter avec une clé d'accès » (passkey) : absent du CDC. | Non affiché. À ajouter au CDC si voulu (plugin `passkey` de Better Auth). |
| E9 | C | « Microsoft Entra ID (SSO) » en dur ; le CDC prévoit un **fournisseur OIDC générique** (attendu v1, §12.2), configurable, jamais imposé (N7). | Non affiché tant qu'aucun fournisseur n'est configuré ; pas de bouton factice. |
| E10 | A | Animation three.js chargée depuis un CDN public (`cdn.jsdelivr.net`). | Scène reproduite (`AuthHero.client.vue`, `app/utils/auth-hero.ts`) avec `three` épinglé et empaqueté par la console, chargé à la demande sur les seuls écrans d'authentification : aucune dépendance réseau tierce. Sans WebGL, le dessin statique la remplace. |
| E11 | C | Marque : « myIT · par Aidalinfo » (connexion) et « par Pulse myIT » (barre latérale), domaine `myit.aidalinfo.fr` ; le nom du produit n'est pas arrêté (§5) et le produit ne dépend pas de Pulse (N7). | Nom du produit dans les fichiers de langue (`app.name`), domaine affiché = hôte réel. |
| E12 | A | Pastille « N agents en ligne » sur l'écran de connexion **avant authentification** : fuite d'information. | Pastille gardée, avec l'hôte et un libellé générique (`auth.hero.status`) : aucun compte d'agents. |
| E13 | B | Pas d'écran d'activation de la 2FA (seulement « Reconfigurer ») ni d'état d'erreur sur la connexion. | Activation dans Paramètres › Sécurité ; erreurs affichées sous le formulaire. |

### 5.3 Périmètre fonctionnel (N1–N10 et lots)

| # | Type | Écart | Traitement |
|---|---|---|---|
| E14 | A | **Alertes et supervision** : filtre « Alertes » (disque C: à 94 %, antivirus désactivé, mises à jour en attente), cloche « Notifications » avec « Voir toutes les alertes », Paramètres › Notifications (serveur hors ligne, espace disque, antivirus, rapport hebdomadaire), intégrations Teams et Webhook. **N1** (pas de supervision/alerting). | Non livré ; à rouvrir seulement par décision du commanditaire. La cloche n'est pas affichée. |
| E15 | A | Transfert vers un **SIEM** (syslog), **clés API**, **Google Workspace** : absents du CDC. | Non livré. |
| E16 | C | « Exécuter un script » : un appareil hors ligne est « mis en file d'attente » ; le lot 2, critère 5, exige qu'une commande vers une machine hors ligne soit **signalée et pas mise en file silencieusement**. | À corriger dans l'écran du lot 2. |
| E17 | B | **Journaux d'événements Windows** (lot 3 : Application, System, Security, filtres niveau/source/identifiant/dates, export, droit distinct pour Security) : aucun écran. L'onglet « Événements » de la maquette est le journal d'audit. | Écran à concevoir pour le lot 3. |
| E18 | B | **Déploiement de paquets et correctifs** (lot 5 : dépôt, état par machine, fenêtres de maintenance, correctifs Windows) : aucun écran. | Écran à concevoir pour le lot 5. |
| E19 | B | **Listes d'IP par organisation** (lot 1 : interface et CLI, validation des CIDR, audit) et **proxy de confiance** (§7.6) : la maquette n'a qu'un interrupteur « Restreindre par adresse IP ». | Éditeur de CIDR à concevoir (tâche du lot 1 qui portera la table `rmm`). Le filtrage applicatif est en place (liste globale d'instance). |
| E20 | B | **Jetons d'enrôlement** (lot 7, S5 : durée, nombre d'usages, révocation) : la boîte « Ajouter un appareil » montre une clé fixe dans l'URL, sans durée ni révocation. | À concevoir avec le lot 7. |
| E21 | B | **Facturation** (lot 12, abonnement par organisation) : aucun écran. | À concevoir avec le lot 12. |
| E22 | C | Écran Serveur : « Base de données MongoDB 7.0 », « Node.js 22 » ; le CDC retient PostgreSQL et des services Rust (§4.5, N4). Résidu de MeshCentral. Courbe « Agents connectés · 24 dernières heures », « Ressources du serveur » (processeur, mémoire, disque) et « Journal du serveur » relèvent de la supervision (N1). « Sauvegarder maintenant » et « Rechercher des mises à jour » lanceraient depuis la console des opérations faites sur l'hôte. | Livré (décision du commanditaire, 2026-11-30) : écran en lecture seule réservé à l'administrateur de l'instance, PostgreSQL et versions réelles ; ni courbe, ni ressources de l'hôte, ni journal, ni bouton d'action. La dernière sauvegarde est celle que déclare `sauvegarder.sh` (`rmm-server record-backup`). |
| E23 | A | Wake-on-LAN (« Réveiller ») et enregistrement vidéo des sessions : non prévus par le CDC. | À trancher avec les lots 2 et 4. |
| E24 | C | Consentement : la maquette le règle par politique d'organisation et par groupe (« Toujours demander », « Ne jamais demander ») ; le CDC exige trois modes **par groupe** : demande, notification, aucun (S9, lot 4 critère 7). Le mode « notification » manque. | À corriger dans l'écran du lot 4. |
| E25 | A | « Supprimer l'organisation » annonce que « les agents seront désinstallés » : comportement non spécifié par le CDC. | Décision du commanditaire (7 décembre 2026, issue #90) : la suppression est refusée (409 `ORGANIZATION_NOT_EMPTY`) tant que l'organisation a un parc : machine non retirée, déploiement planifié ou en cours, campagne de mise à jour en cours, jeton d'enrôlement utilisable, lien de téléchargement non échu, page publique activée. Le texte de l'écran le dit ; rien n'est désinstallé. |

### 5.4 Interface

| # | Type | Écart | Traitement |
|---|---|---|---|
| E26 | B | Aucun **sélecteur de langue** dans la coque (seulement Paramètres › Profil › Langue) ; le lot 1 exige FR/EN. | Langue dans les préférences (comme la maquette) **et** bouton de langue dans l'en-tête, à côté du thème. |
| E27 | A | Directions « papier » et « signal » : propriétés du prototype, aucun contrôle dans l'interface. | Direction graphite seule (§1). |
| E28 | B | États de chargement et d'erreur absents de presque tous les écrans. | Squelettes et messages d'erreur dans le style des états vides de la maquette. |
| E29 | A | Recherche de l'en-tête et palette ⌘K (appareils, utilisateurs, actions). | Non livrées dans le socle : sans les écrans du parc, la palette n'aurait que la navigation. À livrer avec l'écran « Appareils ». |
| E30 | C | Colonne « Groupes » du tableau des utilisateurs et tiroir « Groupes d'utilisateurs / d'appareils accessibles ». | Absents : les groupes de machines et les droits fins relèvent du service Rust (§4.6.2). Colonnes livrées : utilisateur, rôle, double authentification, dernière connexion. |
