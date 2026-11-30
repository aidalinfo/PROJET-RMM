# Installer sur Linux

Installer l’agent sur un poste Linux depuis la console : télécharger le paquet `.deb` ou `.rpm`, vérifier son empreinte, puis lancer la commande d’installation.

## Prérequis

- Un jeton d’enrôlement : voir [Avant de commencer](./getting-started.md#creer-un-jeton-d-enrolement).
- Un compte qui peut utiliser `sudo`.
- Une distribution prise en charge, avec systemd : Debian 12 ou 13, Ubuntu 24.04 ou 26.04, Rocky Linux 9 ou AlmaLinux 9, en x86\_64 (amd64) ou aarch64 (arm64).

## Étape 1 : télécharger le paquet

Dans la fenêtre **Ajouter un appareil**, choisissez le système du poste :

- « Debian, Ubuntu (amd64, .deb) » ou « Debian, Ubuntu (arm64, .deb) » ;
- « Rocky, AlmaLinux (x86\_64, .rpm) » ou « Rocky, AlmaLinux (aarch64, .rpm) ».

Cliquez sur **Télécharger** : la console enregistre le paquet après avoir vérifié son empreinte SHA-256.

## Étape 2 : vérifier l’empreinte sur le poste

Copiez le paquet sur le poste, puis dans son dossier :

```sh rmm-verify=linux file=rmm-agent_1.2.3-1_amd64.deb
sha256sum ./rmm-agent_1.2.3-1_amd64.deb
```

Le résultat doit être identique à l’empreinte affichée par la console.

## Étape 3 : installer

Dans un terminal, placez-vous dans le dossier du paquet et collez la commande affichée par la console. Elle installe le paquet, demande le jeton (la saisie ne s’affiche pas), puis enrôle le poste. Pour Debian ou Ubuntu, elle ressemble à ceci :

```sh rmm-install=debian-amd64 file=rmm-agent_1.2.3-1_amd64.deb
sudo apt-get install -y ./rmm-agent_1.2.3-1_amd64.deb && printf '%s' 'Jeton d’enrôlement : ' && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo rmm-agent install --server-url 'wss://agents.example.com/agent' --pin '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' --enrollment-token-file -; unset RMM_TOKEN
```

Pour Rocky Linux ou AlmaLinux, c’est `dnf` qui installe le paquet :

```sh rmm-install=rhel-x86_64 file=rmm-agent-1.2.3-1.x86_64.rpm
sudo dnf install -y ./rmm-agent-1.2.3-1.x86_64.rpm && printf '%s' 'Jeton d’enrôlement : ' && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo rmm-agent install --server-url 'wss://agents.example.com/agent' --pin '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' --enrollment-token-file -; unset RMM_TOKEN
```

> [!NOTE]
> Copiez toujours la commande depuis la console : elle contient l’adresse et l’empreinte réelles de votre serveur. Les exemples ci-dessus ne sont pas utilisables tels quels.

Le paquet installe l’agent et son service systemd ; la commande `rmm-agent install` enregistre l’adresse du serveur et le jeton, puis active et démarre le service.

## Étape 4 : vérifier

Le poste apparaît dans **Appareils** au bout de quelques secondes. Sur le poste :

```sh
systemctl status rmm-agent
journalctl -u rmm-agent -f
```
