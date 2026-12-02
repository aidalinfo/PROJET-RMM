# Mettre à jour et désinstaller

Mettre l’agent à jour sur le parc, le désinstaller d’un poste, et retirer le poste de la console.

## Mettre à jour l’agent

Les mises à jour se lancent depuis la console, par campagne, dans **Paquets › Mises à jour de l’agent** : l’administrateur de l’instance publie la nouvelle version, puis une campagne la propose aux postes par lots. Chaque agent vérifie le fichier reçu, essaie la nouvelle version et revient seul à l’ancienne si elle ne se connecte pas au serveur.

Pour mettre à jour un Mac à la main, remplacez le binaire puis relancez le service :

```sh
sudo install -m 0755 ./rmm-agent "/Library/Application Support/rmm-agent/bin/rmm-agent"
sudo launchctl kickstart -k system/fr.aidalinfo.rmm-agent
```

> [!WARNING]
> Sur macOS, l’accès complet au disque est à redonner après chaque mise à jour, tant que l’agent n’est pas signé : voir [Installer sur macOS](./macos.md#etape-4-accorder-l-acces-complet-au-disque).

## Désinstaller l’agent

La commande `uninstall` arrête et supprime le service. Par défaut, elle **garde l’identité du poste** : une réinstallation vers le même serveur retrouve la même machine dans la console, sans nouveau jeton. Ajoutez `--purge` pour tout effacer, identité comprise.

Windows, dans PowerShell en administrateur :

```powershell
& 'C:\Program Files\rmm\rmm-agent.exe' uninstall
```

Linux :

```sh
sudo rmm-agent uninstall
```

macOS :

```sh
sudo "/Library/Application Support/rmm-agent/bin/rmm-agent" uninstall
```

Sous Windows, le fichier de l’agent en cours d’exécution n’est supprimé qu’au prochain redémarrage : la commande l’annonce. Sous Linux, vous pouvez aussi retirer le paquet : `sudo apt-get purge rmm-agent` (Debian, Ubuntu) ou `sudo dnf remove rmm-agent` (Rocky, AlmaLinux), qui effacent aussi l’identité.

## Rattacher le poste à un autre serveur

L’identité gardée est liée au serveur d’origine : un autre serveur la refuse. Désinstallez avec `--purge`, puis installez avec un jeton du nouveau serveur.

## Téléphones Android

**Mise à jour.** La campagne se lance de la même façon, dans **Paquets › Mises à jour de l’agent**, une fois la nouvelle version Android publiée. Le téléphone télécharge l’application, vérifie le fichier et son signataire, puis Android demande à l’utilisateur de confirmer l’installation : soit le dialogue du système s’ouvre, soit une notification « Mise à jour … prête » s’affiche (« Touchez pour l’installer »). Sans confirmation, rien n’est installé ; si l’utilisateur refuse, la console indique que la mise à jour a été refusée. Une fois l’application remplacée, elle redémarre seule et la reconnexion avec la nouvelle version termine la mise à jour.

L’autorisation **Mises à jour de l’application** doit être accordée dans l’application : voir [Installer sur Android](./android.md#etape-5-accorder-les-autorisations).

**Désinstallation.** Dans l’application, ouvrez **Réglages**, puis **Délier cet appareil** et confirmez : le téléphone n’est plus joignable par la console, et il faudra un nouveau QR code d’enrôlement pour le relier. Désinstallez ensuite l’application comme toute autre : **Paramètres › Applications › myIT Agent › Désinstaller**.

## Retirer le poste de la console

Désinstaller l’agent ne retire pas le poste de la console : il y reste, hors ligne. Pour le retirer, ouvrez l’appareil dans **Appareils**, puis le menu **Supprimer l’appareil**. Son inventaire est effacé ; son historique (exécutions, déploiements, journal d’audit) reste consultable.

Après une désinstallation avec `--purge`, le poste devra être enrôlé de nouveau avec un nouveau jeton : retirez l’ancienne machine pour éviter un doublon.
