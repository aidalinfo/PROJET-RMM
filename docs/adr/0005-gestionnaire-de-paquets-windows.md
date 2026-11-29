# ADR 0005 — Gestionnaire de paquets Windows : winget (D5)

- **Statut** : accepté
- **Date** : 2026-11-27
- **Décision du jalon 0** : D5 (CDC §14.2, lot 5)

## Question

Le lot 5 déploie des logiciels sur les postes. Le CDC laisse ouvert le gestionnaire de paquets :
winget, Chocolatey, ou les deux. C'est un choix structurant pour la couverture logicielle et pour les
dépendances d'exécution imposées aux postes.

## Contrainte qui décide

L'agent tourne en `SYSTEM`, sans session interactive. Le gestionnaire retenu doit donc fonctionner
**dans ce contexte**, sur un poste tel qu'il sort de l'installation de Windows, sans rien y installer de
plus.

## Test réel

VM Windows 11 Pro ARM64, build 26300.9457, telle qu'installée (aucun outil ajouté). Commandes envoyées
par l'agent du projet en contexte `SYSTEM` (`autorite nt\système`), par l'API d'exécution du lot 2.

| Constat | Résultat |
|---|---|
| Chocolatey présent ? | **Non** (`Get-Command choco` vide) |
| winget présent ? | **Oui** : `Microsoft.DesktopAppInstaller_1.29.379.0_arm64` dans `C:\Program Files\WindowsApps` |
| `winget.exe --version` lancé tel quel en `SYSTEM` | **Échec** : code `-1073741515` (`0xC0000135`, DLL introuvable) |
| Même commande, dossiers `Microsoft.VCLibs.140.00.UWPDesktop`, `Microsoft.VCLibs.140.00` et `Microsoft.UI.Xaml.2.8` (arm64) ajoutés en tête du `PATH` | **Réussite** : `v1.29.380`, code 0 |
| `winget install --id 7zip.7zip --exact --scope machine --silent --accept-source-agreements --accept-package-agreements --disable-interactivity` | **Réussite** en 7 s : « Successfully verified installer hash », « Successfully installed », `C:\Program Files\7-Zip\7z.exe` présent |

Explication : winget est une application empaquetée (MSIX) ; elle n'est pas enregistrée pour le compte
`SYSTEM`, donc ses dépendances de framework ne sont pas résolues automatiquement. L'agent doit localiser
lui-même `winget.exe` (dernière version de `Microsoft.DesktopAppInstaller_*_<arch>__8wekyb3d8bbwe`) et
ses dépendances de framework de la même architecture, et les placer dans le `PATH` du processus.

## Décision

1. **winget est le gestionnaire de paquets pris en charge.** Il est présent sur Windows 10 récent et
   Windows 11 sans rien installer, il vérifie l'empreinte de l'installeur qu'il télécharge, et ses
   installations machine (`--scope machine`) marchent en `SYSTEM` avec la résolution des dépendances
   décrite ci-dessus.
2. **Le dépôt de paquets du serveur (MSI, EXE silencieux) reste le chemin principal** du lot 5 : il ne
   dépend d'aucun tiers, l'agent vérifie taille et SHA-256 avant d'exécuter (CDC §4.3 mécanisme 8). winget
   est une source supplémentaire pour les logiciels courants.
3. **Chocolatey n'est pas pris en charge en v1.** Il n'est pas présent sur les postes : le supporter
   imposerait d'installer un outil tiers en `SYSTEM` sur chaque poste et une dépendance d'exécution au
   dépôt communautaire. Un client qui y tient peut déployer Chocolatey lui-même comme paquet EXE, puis
   l'appeler par un script (lot 2).
4. **Source winget explicite, `winget` par défaut** (2026-11-29, défaut X1 de la recette x86_64, décision
   du commanditaire « source winget par défaut »). L'agent passe toujours `--source` à winget :
   `--source winget` (dépôt communautaire), sauf si la version du paquet précise une autre source
   (champ facultatif `winget_source`, ex. `msstore` pour une application du Microsoft Store, identifiants
   `9N…`). Si les arguments de la version contiennent déjà `--source` (ou `-s`, `--source=…`), l'agent
   n'en ajoute pas : c'est le cas des versions créées avec le contournement `install_args: ["--source",
   "winget"]`.
   **Raison** : sans `--source`, winget interroge toutes ses sources et refuse de choisir dès que l'une
   d'elles est en erreur. Sur Windows 11 Entreprise 26300 tel qu'installé (App Installer 1.21), la source
   `msstore` échoue sur son certificat (épinglage périmé) et `winget install` sort en `0x8A15005E`, alors
   que le paquet est bien dans la source `winget`. Forcer `winget` sans recours aurait exclu les
   applications du Store ; la source par paquet les garde installables en le déclarant.

## Conséquences

- L'agent Windows implémente la localisation de winget et de ses dépendances, journalise la version
  trouvée, et rend une erreur explicite (`winget absent`) au lieu d'un code `0xC0000135`.
- **Postes sans winget** (Windows Server, éditions LTSC, postes où App Installer a été retiré) : la source
  winget y est signalée indisponible par l'agent ; le dépôt MSI/EXE reste utilisable. À documenter dans
  l'exploitation, sans promettre winget partout.
- Les installations winget téléchargent depuis Internet (sources des éditeurs) : un poste sans accès sortant
  ne peut utiliser que le dépôt du serveur.
- **Reste à vérifier** sur une machine x86_64 réelle : même comportement avec les dossiers `_x64__`.
- **Source (décision 4)** : ligne de commande `winget install --id <id> --exact --source <source>
  --scope machine …`. La source est portée par l'ordre d'installation (`PackageSource::Winget.source`,
  facultative), par la version au dépôt (colonne `package_versions.winget_source`, migration 0012) et par
  le formulaire de version de la console. Compatibilité : un agent antérieur ignore le champ et lance
  winget sans `--source` (comportement d'avant, sujet à X1) ; un serveur antérieur ne l'émet pas et un
  agent à jour prend alors `winget`. Une application du Store se déclare avec la source `msstore` et
  reste soumise à l'état de cette source sur le poste (certificat, accès au Store en `SYSTEM`).
  Rattrapage (migration 0013) : une version créée avant le correctif avec un identifiant du Store
  (`^[0-9A-Z]{12}$`, ex. `9NBLGGH4NNS1`), sans source ni `--source`/`-s` dans ses arguments, prend
  `msstore` (elle s'installait quand winget interrogeait toutes ses sources) ; la descente ne défait
  rien, ces lignes ne se distinguant plus d'une source saisie. La console accepte un tel identifiant
  (sans point) dès qu'une source autre que `winget` est renseignée.
