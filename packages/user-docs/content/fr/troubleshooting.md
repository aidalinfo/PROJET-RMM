# Dépannage

Que faire quand un poste n’apparaît pas dans la console, ou quand l’installation échoue.

## Le poste n’apparaît pas dans la console

Regardez d’abord le journal de l’agent sur le poste : il dit pourquoi la connexion échoue.

- Windows : `Get-Content C:\ProgramData\rmm\logs\agent.log -Tail 50`
- Linux : `journalctl -u rmm-agent -n 50`
- macOS : `tail -n 50 "/Library/Logs/rmm-agent/agent.log"`

Puis vérifiez, dans l’ordre :

1. **Le service tourne** : `Get-Service rmm-agent` (Windows), `systemctl status rmm-agent` (Linux), `sudo launchctl print system/fr.aidalinfo.rmm-agent` (macOS).
2. **Le réseau** : le poste doit joindre l’adresse des agents de la commande d’installation, en général sur le port 443. Un pare-feu, un proxy ou une inspection TLS sur ce flux empêchent la connexion.
3. **Le groupe** : le poste rejoint le groupe choisi à la création du jeton. Vérifiez le filtre de groupe dans **Appareils**.

## Le jeton est refusé

Un jeton est refusé quand il a expiré, quand tous ses usages sont consommés, ou quand il a été révoqué. Son état se lit dans **Appareils › Jetons d’enrôlement**. Créez un nouveau jeton et relancez l’installation.

Une seconde installation est refusée tant que l’agent est déjà installé sur le poste : désinstallez-le d’abord (voir [Mettre à jour et désinstaller](./update-uninstall.md#desinstaller-l-agent)).

## Le certificat du serveur est refusé

L’agent vérifie l’empreinte du certificat du serveur donnée par la commande d’installation (`--pin`). Si elle ne correspond plus, l’agent refuse de se connecter. Copiez de nouveau la commande depuis la console ; si l’erreur persiste, prévenez l’administrateur du serveur : le certificat des agents a peut-être changé.

## Aucune version de l’agent n’est proposée

La fenêtre **Ajouter un appareil** n’offre de téléchargement que pour les versions publiées par l’administrateur de l’instance. S’il n’y en a aucune pour votre système, demandez-lui de la publier.

## La commande d’installation n’est pas affichée

Le serveur ne connaît pas encore son adresse publique pour les agents ou l’empreinte de son certificat. C’est un réglage du serveur : prévenez son administrateur.

## L’antivirus ou Windows bloque l’agent

L’agent n’est pas encore signé, et un outil de prise en main à distance ressemble, pour un antivirus, à un logiciel malveillant : Windows SmartScreen ou l’antivirus peuvent le bloquer. Vérifiez d’abord son empreinte (voir [Installer sur Windows](./windows.md#etape-2-verifier-l-empreinte-sur-le-poste)). Si le fichier est conforme, débloquez-le avant l’installation :

```powershell
Unblock-File -Path .\rmm-agent.exe
```

Avec Microsoft Defender, posez ces exclusions dans PowerShell en administrateur, avant l’installation :

```powershell
Add-MpPreference -ExclusionPath 'C:\ProgramData\rmm','C:\Program Files\rmm'
Add-MpPreference -ExclusionProcess 'C:\Program Files\rmm\*'
```

Sur un parc géré, posez-les plutôt par GPO ou par Intune. Avec un autre antivirus, posez les mêmes exclusions (les deux dossiers et les processus du dossier de l’agent) dans sa console d’administration.

## macOS refuse d’ouvrir l’agent

Le message « Apple n’a pas pu confirmer… » vient de la quarantaine posée par le navigateur. La commande de la console la retire ; si vous lancez l’agent autrement, retirez-la sur le seul fichier vérifié : `xattr -d com.apple.quarantine ./rmm-agent`. Ne désactivez pas Gatekeeper.

## Prendre la main échoue sur un Mac

La console affiche la cause du refus :

- **« Enregistrement de l’écran » n’est pas accordée** (`screen_recording_denied`) ou **« Accessibilité » n’est pas accordée** (`accessibility_denied`) : accordez l’autorisation à `rmm-agent` sur le Mac, puis relancez (voir [Installer sur macOS](./macos.md#prise-en-main-a-distance)).
- **L’agent n’a pas pu lancer l’assistant de capture** (`helper_launch_failed`) : le fichier de l’agent, ou un dossier au-dessus, n’est pas accessible au compte de l’utilisateur du Mac. L’agent corrige ces droits à son démarrage : redémarrez-le (`sudo launchctl kickstart -k system/fr.aidalinfo.rmm-agent`) et relancez. Le journal de l’agent dit ce qui bloque.
- **L’assistant de capture s’est arrêté sans répondre** (`helper_exited`) : regardez `/Library/Logs/rmm-agent/launchd-stderr.log` et le journal de l’agent.

Avec un agent **0.2.0 ou antérieur**, la prise en main échoue avec `helper_exited`, et `launchd-stderr.log` contient `sudo: unable to execute … Permission denied` : le dossier de l’agent est fermé à l’utilisateur du Mac. Mettez l’agent à jour (la nouvelle version corrige les droits seule), ou, en attendant, sur le Mac :

```sh
sudo chmod 711 "/Library/Application Support/rmm-agent"
sudo chmod 755 "/Library/Application Support/rmm-agent/bin"
```

> [!NOTE]
> Ce contournement ne sert qu’aux agents 0.2.0 et antérieurs : il disparaîtra de cette page quand tous les postes auront une version corrigée. Il ne rend lisible ni la configuration ni l’identité de l’agent, qui restent réservées à root.

## Prendre la main échoue sur un poste Linux

La console affiche la cause du refus :

- **Session Wayland non prise en charge** (`wayland_session`) : sous Wayland, la prise en main fonctionne avec **GNOME** et **KDE Plasma**, à partir de l’agent 0.4. Pour un autre bureau (Sway, Hyprland…), ou avec un agent plus ancien, choisissez une session X11 à l’écran de connexion, ou mettez l’agent à jour.
- **La session GNOME est verrouillée** (`session_locked`) : GNOME interdit tout partage de l’écran tant que la session est verrouillée. L’utilisateur doit la déverrouiller ; l’agent ne le fait pas à sa place.
- **Le bureau Wayland a refusé l’accès** (`compositor_refused`) : sous KDE Plasma 5.27 à 6.7, l’agent est autorisé par le fichier `/usr/share/applications/rmm-agent-desktop.desktop` du paquet `rmm-agent`, pris en compte par la session quelques secondes après l’installation. Si le refus persiste juste après la première installation, l’utilisateur ferme puis rouvre sa session. Vérifiez que ce fichier existe ; le journal de l’agent (`journalctl -u rmm-agent`) donne le détail.
- **PipeWire est absent ou injoignable** (`pipewire_unavailable`) : sous Wayland, l’image de l’écran passe par PipeWire, normalement installé avec GNOME et KDE Plasma (paquets `pipewire` et `libpipewire-0.3`). Vérifiez que le service tourne dans la session de l’utilisateur : `systemctl --user status pipewire` (sous le compte de l’utilisateur).
