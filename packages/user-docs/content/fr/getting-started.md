# Avant de commencer

Ce qu’il faut réunir avant d’installer un agent sur un poste : un rôle qui permet d’enrôler, un jeton d’enrôlement, un accès administrateur au poste et une sortie réseau vers le serveur.

## Ce qu’est un agent

L’agent est un service installé sur chaque poste à administrer. Il se connecte de lui-même au serveur et n’ouvre **aucun port en écoute** sur le poste : seul le poste ouvre une connexion sortante vers le serveur.

Une fois enrôlé, le poste apparaît dans **Appareils**, dans le groupe choisi à la création du jeton.

## Votre rôle dans la console

Pour installer un agent, il faut pouvoir créer des jetons d’enrôlement : rôles **Propriétaire**, **Administrateur** ou **Technicien** de l’organisation. Le rôle **Lecture seule** ne voit pas le bouton « Ajouter un appareil ».

## Systèmes pris en charge

- **Windows** : Windows 10 et 11, Windows Server, en x64 ; Windows 11 en ARM64. Voir [Installer sur Windows](./windows.md).
- **Linux** : Debian 12 et 13, Ubuntu 24.04 et 26.04 (paquet `.deb`), Rocky Linux 9 et AlmaLinux 9 (paquet `.rpm`), en x86\_64 ou aarch64. Voir [Installer sur Linux](./linux.md).
- **macOS** : les deux dernières versions majeures, sur Mac Apple Silicon ou Intel. Voir [Installer sur macOS](./macos.md).
- **Android** : téléphones et tablettes sous Android 10 ou plus récent, en assistance accompagnée (prise en main avec l’accord de l’utilisateur). Voir [Installer sur Android](./android.md). iOS et iPadOS ne sont pas pris en charge.

Sur un autre système ou une autre version, l’agent peut démarrer, mais rien n’y est testé ni garanti.

## Créer un jeton d’enrôlement

Le jeton autorise un poste à rejoindre votre organisation. Dans la console :

1. Ouvrez **Appareils**, puis **Ajouter un appareil**.
2. Donnez un libellé au jeton (par exemple « Déploiement agence Paris ») et choisissez le **groupe de destination** des postes.
3. Choisissez la **durée de validité** (de 1 heure à 30 jours) et le **nombre d’usages** : un usage par poste à installer.
4. Cliquez sur **Créer le jeton**, puis copiez-le.

> [!WARNING]
> Le jeton n’est affiché qu’une seule fois : le serveur n’en garde que l’empreinte. Copiez-le avant de fermer la fenêtre. Si vous le perdez, révoquez-le dans **Appareils › Jetons d’enrôlement** et créez-en un autre.

La même fenêtre propose ensuite le téléchargement de l’agent et la commande d’installation du système choisi. Les guides par système décrivent la suite.

## Le poste et le réseau

- Un compte **administrateur** sur le poste : invite PowerShell administrateur sous Windows, `sudo` sous Linux et macOS.
- Une **sortie réseau** vers l’adresse des agents donnée par la commande d’installation (par exemple `wss://agents.example.com/agent`), en général sur le port 443. Un pare-feu ou un proxy qui bloque cette adresse empêche l’enrôlement.

## Le jeton ne s’écrit jamais dans une commande

Les commandes de la console demandent le jeton **au clavier**, puis le transmettent à l’agent par son entrée standard. Il n’apparaît ni dans l’historique du terminal, ni dans la liste des processus du poste. Ne le collez jamais en argument d’une commande, ni dans un script partagé.
