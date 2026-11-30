# Installer sur macOS

Installer l’agent sur un Mac depuis la console, puis lui accorder à la main l’accès complet au disque. L’agent n’est pas encore signé par Apple : l’installation se fait poste par poste.

## Prérequis

- Un jeton d’enrôlement : voir [Avant de commencer](./getting-started.md#creer-un-jeton-d-enrolement).
- Un compte administrateur sur le Mac.
- Une des deux dernières versions majeures de macOS, sur Mac Apple Silicon ou Intel.

> [!WARNING]
> L’agent macOS n’est ni signé ni notarisé. Sans outil de gestion des Mac (MDM), il faut intervenir sur chaque poste : retirer la quarantaine (la commande de la console le fait) et accorder les autorisations à la main (étape 4).

## Étape 1 : télécharger l’agent

Dans la fenêtre **Ajouter un appareil**, choisissez « macOS, Apple Silicon » ou « macOS, Intel », puis cliquez sur **Télécharger**. Le fichier `rmm-agent` est le même pour les deux : il fonctionne sur les deux types de Mac.

## Étape 2 : vérifier l’empreinte

Dans le Terminal, placez-vous dans le dossier du fichier :

```sh rmm-verify=macos file=rmm-agent
shasum -a 256 ./rmm-agent
```

Le résultat doit être identique à l’empreinte affichée par la console. S’il diffère, n’installez pas ce fichier.

## Étape 3 : installer

Collez la commande affichée par la console. Elle retire l’attribut de quarantaine posé par le navigateur, rend le fichier exécutable, demande le jeton (la saisie ne s’affiche pas), puis installe l’agent. Elle ressemble à ceci :

```sh rmm-install=macos-arm64 file=rmm-agent
xattr -d com.apple.quarantine ./rmm-agent 2>/dev/null; chmod +x ./rmm-agent && printf '%s' 'Jeton d’enrôlement : ' && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo ./rmm-agent install --server-url 'wss://agents.example.com/agent' --pin '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' --enrollment-token-file -; unset RMM_TOKEN
```

> [!NOTE]
> Copiez toujours la commande depuis la console : elle contient l’adresse et l’empreinte réelles de votre serveur. L’exemple ci-dessus n’est pas utilisable tel quel.

L’agent se copie dans `/Library/Application Support/rmm-agent` et démarre comme service du système. Ne désactivez jamais Gatekeeper pour installer l’agent : retirer la quarantaine du seul fichier vérifié suffit.

## Étape 4 : accorder l’accès complet au disque

Sans cette autorisation, les commandes et le terminal lancés depuis la console reçoivent « Operation not permitted » sur les dossiers protégés de macOS (Documents, Bureau, Téléchargements…). L’inventaire du poste fonctionne sans elle.

1. Ouvrez **Réglages Système › Confidentialité et sécurité › Accès complet au disque**.
2. Cliquez sur **+**, puis tapez `⇧⌘G` et saisissez `/Library/Application Support/rmm-agent/bin/rmm-agent`.
3. Ajoutez le fichier et activez l’interrupteur.

> [!WARNING]
> Tant que l’agent n’est pas signé, cette autorisation est liée au fichier : elle est à retirer et à redonner après chaque mise à jour de l’agent.

## Étape 5 : vérifier

Le Mac apparaît dans **Appareils** au bout de quelques secondes. Sur le poste :

```sh
sudo launchctl print system/fr.aidalinfo.rmm-agent | head -20
tail -f "/Library/Logs/rmm-agent/agent.log"
```

## Ce qui est propre à Windows

La lecture des journaux d’événements et l’installation des correctifs sont propres à Windows : elles ne sont pas proposées sur Mac. Les commandes, le terminal, l’inventaire et le transfert de fichiers fonctionnent.
