# ADR 0015 — Installeurs de l'agent téléchargés depuis la console

- **Statut :** acceptée
- **Date :** 30 novembre 2026
- **Points du CDC :** S5 (enrôlement), S11 (aucun secret en argument), §7.5 (cloisonnement, C3), §9.2
  (systèmes cibles) ; ADR 0007 (versions publiées), ADR 0004 (cloisonnement)

## Contexte

En production depuis le 30 novembre 2026. Un technicien sans accès à Sève ni au dépôt doit pouvoir
installer un agent sur un poste **depuis la console seule**. Avant cette décision :

- « Ajouter un appareil » n'affichait qu'une commande PowerShell qui supposait `rmm-agent.exe` déjà
  présent dans le dossier ; rien pour Linux ni macOS ;
- les binaires n'existaient que comme **artefacts de CI** (`agent-windows.yml`, `agent-linux.yml`,
  `agent-macos.yml`, gardés 30 jours), inaccessibles au technicien ;
- l'instance tenait déjà un catalogue de **versions publiées** (`rmm.agent_releases`, ADR 0007) :
  binaire nu par version × système × architecture, dans le dépôt des binaires (adressé par son SHA-256,
  taille et empreinte calculées par le serveur), publié par l'administrateur de l'instance.

Ce que demande chaque système (vérifié dans le code de l'agent) :

| Système | Installeur | Pourquoi |
|---|---|---|
| Windows | `rmm-agent.exe` nu | `rmm-agent.exe install` se copie dans `C:\Program Files\rmm` et enregistre le service |
| macOS | `rmm-agent` universel nu | `install.sh` de l'archive ne fait que retirer la quarantaine puis lancer `rmm-agent install`, qui se copie (`crates/agent-macos/src/install.rs`, `current_exe`) |
| Linux | paquet `.deb` / `.rpm` | le binaire seul ne suffit pas : l'unité systemd et les répertoires viennent du paquet (`crates/agent-linux/src/install.rs`) |

## Options

1. **Nouvelle table `agent_installers`.** Isole les campagnes de tout risque, mais double le catalogue
   (publication, retrait, empreinte, droits) et donne deux vérités pour le même binaire Windows.
2. **Étendre `agent_releases` d'un type de fichier (retenu).** Colonne `kind` : `binary` (défaut, lignes
   existantes), `deb`, `rpm` ; `deb` et `rpm` réservés à Linux (contrainte en base et contrôle du dépôt).
   Unicité par version × système × architecture × type. Windows et macOS : l'installeur **est** le
   binaire d'auto-mise à jour (une seule vérité, une seule empreinte).
3. **Archive macOS `.tar.gz` comme installeur.** Inutile : le binaire universel suffit (voir tableau) et
   l'architecture `universal` n'existe pas dans le protocole (`Arch` de `rmm-protocol`). Le binaire
   universel est publié pour `x86_64` et pour `aarch64` (même fichier, même empreinte ; le dépôt le
   stocke une fois).

Le risque de l'option 2 est qu'une campagne pousse un `.deb` comme binaire d'agent. Toute requête qui
choisit ou sert un binaire de mise à jour filtre `kind = 'binary'` : version publiée pour une campagne,
choix du binaire par machine, réservation de l'envoi, octroi du téléchargement à l'agent
(`crates/server-core/src/repo/agent_updates.rs`). Test : une version publiée seulement en `.deb` est
refusée à la création d'une campagne (`db_mises_a_jour.rs`). Côté console, `publishedVersions` ignore les
paquets.

## Accès au téléchargement

- **Route** `GET /api/v1/agent-releases/{id}/file` sur l'API opérateur, jeton Better Auth de la console
  (`Authorization: Bearer`). Capacité exigée : **`manage_enrollment`**, celle qui crée le jeton
  d'enrôlement (qui enrôle installe). Toute la chaîne de l'API s'applique : organisation active, **liste
  d'IP de l'organisation** (S14), refus audités.
- **Ressource de l'instance, pas de l'organisation.** Un binaire d'agent est le même pour toutes les
  organisations ; `agent_releases` reste l'exception déclarée du test C3 (`INSTANCE_TABLES`). Le
  téléchargement ne lit ni n'écrit aucune donnée d'une autre organisation : la seule écriture est l'audit
  `agent_release.download` (version, système, architecture, type, empreinte) **dans l'organisation du
  demandeur**. Le test C3 HTTP éprouve la route (introuvable pour un identifiant inconnu, rien de B dans
  la réponse) et la matrice des rôles l'inclut (lecteur refusé).
- **Version retirée : `404`.** Le retrait d'urgence coupe aussi les installations.
- **Intégrité.** Réponse `application/octet-stream`, `ETag` = SHA-256, `Content-Disposition` au nom
  publié (caractères sûrs seulement), `Cache-Control: no-store`, `nosniff`. La console calcule le SHA-256
  du fichier reçu et **refuse de l'enregistrer** s'il diffère du catalogue ; elle affiche l'empreinte et
  la commande qui la recalcule sur le poste.

## Commandes d'installation

Une ligne par système, construite par la console à partir de l'URL du plan agent et de l'empreinte du
certificat rendues par le serveur à la création du jeton (`install` du DTO) ; jamais de commande si
l'une manque. Le jeton est **lu au clavier sans écho** (`Read-Host` ; `IFS= read -rs`, compatible bash et
zsh) puis passé sur l'entrée standard (`--enrollment-token-file -`, par `printf`, commande interne : absent
de la liste des processus). Une seule ligne : collée dans un terminal, elle est lue en entier avant de
s'exécuter, et la lecture du jeton n'avale pas la suite du texte collé. Les noms de fichier sont pris du
catalogue et refusés s'ils contiennent un caractère à échapper.

## Lien de téléchargement direct (`curl` depuis le poste) : évalué, non retenu ici

Utile pour éviter de copier le fichier à la main, mais non trivial à rendre sûr :

- le poste cible n'a pas de session console ; un lien porteur d'un jeton dans l'URL finit dans les
  journaux du proxy et l'historique du shell : il faudrait un jeton **aléatoire, haché en base, court
  (minutes), à usage limité**, lié à une organisation et à une version, révocable, audité à l'usage ;
- servi par l'API opérateur, il serait soumis à la liste d'IP de l'organisation (souvent restreinte aux
  postes des techniciens, pas aux postes clients) ; servi par l'écouteur agents (`/packages/…`, comme les
  mises à jour), son certificat est épinglé, pas reconnu par `curl` sans `--pinnedpubkey` ;
- la table de jetons serait une **ressource d'organisation** (C3 : ajout au test d'étanchéité).

C'est un lot à part, à décider par le commanditaire ; aucun accès anonyme n'est ouvert par cette décision.

## Conséquences

- Migration `0014_installeurs_agent` (réversible : la descente supprime les paquets du catalogue, leurs
  fichiers restent orphelins dans le dépôt).
- `PUT /agent-releases` prend `kind` (défaut `binary`) ; la page *Versions publiées* propose le type.
- Chaîne de publication : `tools/release/publish-agents.mjs`, lancé par l'administrateur de l'instance
  après `seve ci download` des artefacts du tag, jeton dans `RMM_JWT` (jamais en argument, jamais dans un
  workflow). Procédure : `docs/exploitation/release.md` § 2.
- Avant la première publication d'une version, « Ajouter un appareil » le dit (« aucune version
  publiée pour ce système ») et propose l'enrôlement seul pour Linux.
