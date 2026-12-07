# Installer sur Android

Installer l’application myIT Agent sur un téléphone ou une tablette Android, la relier à la console, puis prendre la main avec l’accord de l’utilisateur. L’application n’est pas sur le Play Store : elle s’installe depuis un fichier (APK).

## Prérequis

- Un téléphone ou une tablette sous **Android 10 ou plus récent**. Version testée : Samsung Galaxy Tab A8 sous Android 14.
- Un rôle qui permet de créer des jetons d’enrôlement : voir [Avant de commencer](./getting-started.md#votre-role-dans-la-console).
- Une version Android de l’application publiée sur le serveur par l’administrateur de l’instance (**Mises à jour de l’agent**). Sans elle, la console indique qu’aucune version n’est disponible.
- Une connexion Internet sur le téléphone (Wi-Fi ou données mobiles).

> [!NOTE]
> Sur Android, l’agent sert à l’**assistance accompagnée** : l’utilisateur accepte chaque prise en main, devant son téléphone. Les commandes, le terminal, le transfert de fichiers et les scripts ne sont pas proposés sur Android.

## Étape 1 : donner l’application au téléphone

Deux façons de faire parvenir l’application à l’utilisateur.

**La page de téléchargement de l’organisation**, un lien permanent à envoyer par e-mail ou par message. Un propriétaire ou un administrateur de l’organisation l’active :

1. Ouvrez **Paramètres › Politiques de sécurité**, carte « Page de téléchargement de l’application Android ».
2. Activez **Activer la page de téléchargement**, puis copiez le **Lien de la page** (`https://<console>/d/<identifiant>`).
3. Si vous le souhaitez, définissez un **mot de passe de la page** (8 caractères au moins) : il est demandé avant le téléchargement. Donnez-le à l’utilisateur à part.
4. Envoyez le lien à l’utilisateur du téléphone.

La page propose la dernière version publiée de l’application (version, taille, empreinte SHA-256) et rappelle les étapes d’installation. Elle ne donne jamais de jeton d’enrôlement : le téléphone se relie ensuite avec un QR code que vous lui donnez à part (étape 4).

**Régénérer le lien** remplace le lien : l’ancien cesse aussitôt de fonctionner. Après 10 mots de passe faux en 15 minutes, la page refuse les essais pendant un quart d’heure. Chaque changement de ce réglage, chaque téléchargement et chaque mot de passe faux est inscrit au journal d’audit.

**Le QR code de téléchargement**, quand vous êtes à côté du téléphone : la fenêtre **Ajouter un téléphone Android** (étape 4) affiche d’abord un QR code qui télécharge l’application. Son lien est valable pour une durée limitée, affichée sous le QR code.

## Étape 2 : installer l’application

Sur le téléphone, ouvrez le lien (ou scannez le QR code avec l’appareil photo), puis touchez **Télécharger l’application**. Ouvrez ensuite le fichier téléchargé. Android pose alors deux questions, propres aux applications installées hors du Play Store :

1. **Applications inconnues** : Android demande d’autoriser l’installation depuis le navigateur. Touchez « Paramètres », activez « Autoriser depuis cette source », puis revenez en arrière et touchez « Installer ».
2. **Play Protect** : s’il affiche un avertissement, touchez « Plus de détails », puis « Installer quand même ».

L’application s’appelle **myIT Agent**.

## Étape 3 : autoriser les paramètres restreints

Une application installée depuis un fichier ne peut pas activer de service d’accessibilité tant que l’utilisateur ne l’a pas permis : Android affiche « Paramètre restreint ». Avant d’activer l’accessibilité (étape 5) :

1. Ouvrez la fiche de l’application : **Paramètres › Applications › myIT Agent**.
2. Touchez **⋮** en haut à droite, puis **Autoriser les paramètres restreints**, et confirmez.

Vous n’avez pas à chercher cette fiche : tant que le contrôle à distance n’est pas activé, l’application affiche l’écran **Activer le contrôle à distance**, dont le bouton ouvre le bon réglage (la fiche de l’application si Android bloque, sinon le service d’accessibilité). Revenez ensuite dans l’application : elle vérifie d’elle-même et passe à la suite.

> [!TIP]
> Si le menu ⋮ ne propose pas cette option, essayez d’abord d’activer le service d’accessibilité (étape 5) : sur certains téléphones, l’option n’apparaît qu’après ce premier refus d’Android.

Sur certains appareils, la fiche de l’application n’a **aucun menu ⋮**, même après ce refus (constaté sur une Galaxy Tab A8, Android 14, One UI 6, affichage des Paramètres en deux volets), et la recherche des Paramètres ne trouve pas l’option. Le technicien lève alors le blocage depuis un ordinateur : options pour les développeurs et **débogage USB** activés sur l’appareil, appareil branché en USB, puis :

```sh
adb shell cmd appops set fr.pulsemyit.rmm ACCESS_RESTRICTED_SETTINGS allow
```

Activez ensuite le service d’accessibilité (étape 5). Ne repassez pas cette autorisation à `ignore` : Android coupe aussitôt le service d’accessibilité déjà activé.

## Étape 4 : relier le téléphone à la console

Dans la console :

1. Ouvrez **Appareils › Jetons d’enrôlement**, puis **Ajouter un téléphone Android**. Vous pouvez aussi partir de **Ajouter un appareil** (liste du parc ou jetons d’enrôlement) et choisir **Android (téléphone, tablette)** dans la liste **Système du poste**, une fois le jeton créé : la fenêtre affiche alors les mêmes QR codes.
2. Choisissez le groupe de destination, la durée de validité et le nombre d’usages, puis créez le jeton.
3. La fenêtre affiche deux QR codes : **1. Télécharger l’application** et **2. Enrôler le téléphone**, avec l’empreinte SHA-256 du certificat du serveur.

> [!WARNING]
> Le QR code d’enrôlement contient le jeton : il n’est affiché qu’une seule fois. Montrez-le au téléphone avant de fermer la fenêtre, et ne le diffusez pas.

Sur le téléphone, ouvrez myIT Agent : l’écran « Relier cet appareil » s’affiche. Touchez **Scanner le QR code**, autorisez l’accès à la caméra, puis cadrez le QR code d’enrôlement. Le lien lu remplit l’écran : vérifiez-le, puis touchez **Relier**. Rien n’est relié sans ce geste.

> [!NOTE]
> Scannez ce QR code **depuis l’application**, pas avec l’appareil photo du téléphone : l’appareil photo ne sait pas ouvrir un lien d’enrôlement. Les images de la caméra restent sur le téléphone : elles ne sont ni enregistrées ni envoyées.

Sans caméra, si vous refusez son accès, ou si le QR code ne peut pas être scanné :

- **Coller** : collez le lien d’enrôlement (`rmm-enroll:v1?url=…&fp=…&token=…`) s’il vous a été transmis ;
- **Saisie détaillée** : saisissez l’adresse du serveur (`wss://…`), l’empreinte du certificat (SHA-256) et le jeton d’enrôlement.

Le jeton ne sert qu’une fois. Une fois relié, le téléphone apparaît dans **Appareils**, dans le groupe choisi, avec son inventaire : modèle, version d’Android, correctif de sécurité, batterie, réseau, stockage.

## Étape 5 : accorder les autorisations

L’écran **Autorisations** de l’application liste ce qu’il reste à accorder. Touchez **Activer** sur chaque ligne :

1. **Notifications** : pour prévenir l’utilisateur d’une demande de prise en main.
2. **Demandes en plein écran** : la demande s’affiche comme un appel, même téléphone verrouillé.
3. **Service d’accessibilité** : permet au technicien de toucher l’écran et de saisir du texte. Sans lui, le technicien peut seulement **voir** l’écran. **Activer** ouvre l’écran **Activer le contrôle à distance** : il explique ce que fait le service d’accessibilité (et ce qu’il ne fait pas), puis **Accepter et ouvrir le réglage** mène au bon réglage ; **Refuser** ferme l’écran. S’il est grisé, voir l’étape 3.

> [!NOTE]
> Une application ne peut pas s’accorder elle-même l’accessibilité : seul l’utilisateur du téléphone peut l’activer. Tant qu’elle manque, l’application le rappelle : écran **Activer le contrôle à distance** à l’ouverture, bandeau sur l’accueil et notification persistante.
4. **Fonctionnement en arrière-plan** : garde le téléphone joignable écran éteint (Android cesse d’optimiser la batterie pour l’application).
5. **Mises à jour de l’application** : permet d’installer les mises à jour envoyées par la console, toujours après confirmation de l’utilisateur. Cette ligne n’existe pas dans la version Google Play de l’application, mise à jour par le Play Store.

Quand tout est accordé, l’écran affiche « Toutes les autorisations nécessaires sont accordées ». Touchez **Continuer** : l’accueil indique « Relié au service informatique ».

## Prise en main à distance

Depuis la fiche du téléphone dans la console, cliquez sur **Prendre la main**. L’utilisateur doit être devant le téléphone : il accepte le partage de son écran **à chaque session**.

Sur le téléphone :

1. La demande s’affiche en plein écran, comme un appel : « … souhaite prendre la main ». L’utilisateur choisit **Autoriser**, **Voir seulement** (le technicien voit sans pouvoir agir) ou **Refuser**. Sans réponse, la demande est refusée au bout de 30 secondes.
2. Android affiche ensuite son propre dialogue de partage d’écran. Si le téléphone propose de partager une seule application, choisir **Tout l’écran** (ou « Écran entier », selon le téléphone), puis **Démarrer**. Sinon, toucher simplement **Démarrer**.
3. Pendant la session, une bordure et une bulle rappellent que l’écran est partagé. La bulle permet de mettre le contrôle en pause (**Pause contrôle**, puis **Reprendre**) ; la notification permet d’**Arrêter** la session à tout moment. Sans l’accessibilité (en **Voir seulement**, par exemple), la bordure et la bulle ne peuvent pas s’afficher : une notification « Écran partagé avec … » s’affiche alors en haut de l’écran et reste dans le volet, avec **Arrêter**.
4. **Verrouiller le téléphone met fin à la session** : le technicien ne voit pas l’écran verrouillé et ne peut plus agir. Pour reprendre, il refait une demande, que l’utilisateur accepte de nouveau.
5. À la fin, l’application affiche un récapitulatif (durée, gestes du technicien, textes saisis) et demande « Votre problème est-il résolu ? ». **Pas encore** envoie une demande d’aide au technicien.

Dans la console, le technicien touche l’écran à la souris (cliquer pour toucher, maintenir et faire glisser pour balayer), dispose des boutons **Retour**, **Accueil**, **Applications récentes** et **Volet des notifications**, peut **saisir du texte** dans le champ actif du téléphone et **envoyer un message** affiché dans la bulle. Si l’utilisateur met le contrôle en pause, l’écran reste visible mais les actions ne sont plus transmises.

Si l’accessibilité n’est pas activée sur le téléphone, la barre de la console affiche **Contrôle indisponible : l’accessibilité n’est pas activée sur le téléphone** et les boutons sont désactivés : l’écran reste visible. Cliquez sur **Demander l’activation** : le téléphone affiche l’écran **Activer le contrôle à distance** (ou une notification à toucher). Dès que l’utilisateur a activé le service, les commandes reviennent, sans rouvrir la session. Côté téléphone, après **Autoriser**, cet écran s’ouvre aussi de lui-même quand l’accessibilité manque.

## Demander de l’aide depuis le téléphone

Sur l’accueil de l’application, l’utilisateur touche **Demander de l’aide**, décrit le problème en quelques mots s’il le souhaite, puis touche **Envoyer**.

Dans la console, le téléphone porte la pastille **Demande d’aide** dans **Appareils** (filtre « Demandes d’aide »), et sa fiche affiche un bandeau avec le message. **Prendre la main** clôt la demande ; **Clore** la clôt sans prise en main.

Si le téléphone n’est pas relié au serveur, l’application affiche « Demande non envoyée » : la demande n’est pas partie. L’utilisateur vérifie sa connexion Internet et réessaie, ou contacte le support par un autre moyen.

## Mettre à jour et désinstaller

Les mises à jour de l’application partent de la console, comme pour les autres agents ; Android demande toujours une confirmation sur le téléphone. Si l’application a été installée depuis **Google Play** (une fois publiée sur le Play Store par votre éditeur), c’est le Play Store qui la met à jour : une campagne de la console indique alors ce téléphone comme « Non prise en charge ». Pour retirer l’application, l’utilisateur délie d’abord le téléphone. Voir [Mettre à jour et désinstaller](./update-uninstall.md#telephones-android).

## Limites

- **Android 10 ou plus récent** seulement.
- **Pas d’iOS ni d’iPadOS** : Apple ne permet pas à une application de piloter un iPhone ou un iPad.
- Pas de commandes, de terminal, de transfert de fichiers, de paquets ni de journaux sur Android : seuls l’inventaire, la prise en main et les demandes d’aide sont proposés.
- La prise en main exige la présence de l’utilisateur : pas d’accès sans surveillance.
