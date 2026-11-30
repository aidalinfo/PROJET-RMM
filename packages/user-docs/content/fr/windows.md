# Installer sur Windows

Installer l’agent sur un poste Windows depuis la console : télécharger le fichier, vérifier son empreinte, puis lancer la commande d’installation dans PowerShell en administrateur.

## Prérequis

- Un jeton d’enrôlement : voir [Avant de commencer](./getting-started.md#creer-un-jeton-d-enrolement).
- Un compte administrateur sur le poste.
- Windows 10 ou 11, ou Windows Server, en x64 ; ou Windows 11 en ARM64.

## Étape 1 : télécharger l’agent

Dans la fenêtre **Ajouter un appareil**, une fois le jeton créé, choisissez le système du poste : « Windows 10/11, Windows Server (x64) » ou « Windows 11 (ARM64) ». Cliquez sur **Télécharger** : la console enregistre `rmm-agent.exe` après avoir vérifié son empreinte SHA-256.

Si aucune version n’est proposée, l’administrateur de l’instance n’a pas encore publié l’agent pour ce système : demandez-lui de le faire.

## Étape 2 : vérifier l’empreinte sur le poste

Copiez le fichier sur le poste, ouvrez PowerShell dans son dossier, puis lancez :

```powershell rmm-verify=windows file=rmm-agent.exe
(Get-FileHash .\rmm-agent.exe -Algorithm SHA256).Hash.ToLower()
```

Le résultat doit être identique à l’empreinte affichée par la console. S’il diffère, n’installez pas ce fichier.

## Étape 3 : installer

Ouvrez **PowerShell en administrateur** (clic droit, « Exécuter en tant qu’administrateur »), placez-vous dans le dossier du fichier et collez la commande affichée par la console. Elle ressemble à ceci, avec l’adresse et l’empreinte de votre serveur :

```powershell rmm-install=windows-x64 file=rmm-agent.exe
$token = Read-Host -Prompt "Jeton d’enrôlement"; $token | .\rmm-agent.exe install --server-url 'wss://agents.example.com/agent' --pin '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' --enrollment-token-file -
```

Collez le jeton quand il est demandé, puis validez. L’agent se copie dans `C:\Program Files\rmm`, s’enregistre comme service Windows (démarrage automatique) et démarre.

> [!NOTE]
> Copiez toujours la commande depuis la console : elle contient l’adresse et l’empreinte réelles de votre serveur. L’exemple ci-dessus n’est pas utilisable tel quel.

## Étape 4 : vérifier

Le poste apparaît dans **Appareils** au bout de quelques secondes, dans le groupe du jeton. Sur le poste, le service s’appelle `rmm-agent` :

```powershell
Get-Service rmm-agent
Get-Content C:\ProgramData\rmm\logs\agent.log -Tail 50
```

## Avertissement de Windows

L’agent n’est pas encore signé : Windows ou l’antivirus peuvent afficher un avertissement « éditeur inconnu ». Vérifiez l’empreinte (étape 2) avant de passer outre. Si l’antivirus bloque le fichier, voir [Dépannage](./troubleshooting.md).
