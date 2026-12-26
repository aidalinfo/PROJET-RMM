# ADR 0044 — Signature détachée des mises à jour de l'agent

- **Statut** : proposé. Vérification par l'agent, transport par le serveur, signature en CI et gardes de
  publication réalisés ; clés publiques en place. Signature au tag avec le vrai secret faite pour la 0.17.25 ;
  mise à jour d'un vrai poste vers cette version pas encore essayée
- **Date** : 2026-12-25
- **Exigences** : CDC §4.3 mécanisme 7, §7.1 S6, annexe C.5 ; point d'accroche prévu par
  l'[ADR 0007](0007-auto-mise-a-jour.md)
- **Liens** : [ADR 0017](0017-signature-agent-macos.md) (macOS),
  [ADR 0020](0020-prise-en-main-des-smartphones.md) (Android),
  [ADR 0032](0032-signature-agent-windows-azure-artifact-signing.md) (Windows)

## Question

Avant une mise à jour automatique, l'agent vérifie la taille et le SHA-256 annoncés par son serveur. Il ne
vérifie pas **qui a produit** le binaire. Comment ajouter cette preuve sur Windows, Linux et macOS, sans
laisser un seul poste bloqué, et en laissant une instance auto-hébergée ou un agent compilé par un tiers
utiliser sa propre clé ?

Décision du commanditaire (25/12/2026) : la clé privée est gardée sur son poste, partagée avec l'équipe, et
présente dans la CI Sève, qui signe au tag. Cet ADR ne rouvre pas ce choix ; il en écrit la portée.

## Options

| Option | Verdict |
|---|---|
| S'appuyer sur les signatures du système (Authenticode, certificat interne macOS) | Écarté : trois mécanismes différents, rien sous Linux, et ces signatures ne disent ni la version ni l'architecture attendues. |
| minisign, GPG, Sigstore | Écarté : une dépendance de plus dans l'agent ou une vérification en ligne, pour le même calcul Ed25519. |
| **Ed25519 sur un court message texte** (retenu) | `ed25519-dalek` est déjà une dépendance directe de l'agent (clé d'identité) ; Node signe et vérifie sans paquet ajouté. |

## Décision

### 1. Format

Le message signé est du texte ASCII, une ligne par champ, chaque ligne finie par `\n` :

```
palmi-agent-update-v1
version=0.18.0
os=linux
arch=x86_64
size=12345678
sha256=<64 chiffres hexadécimaux minuscules>
```

- La première ligne sépare cet usage de tout autre usage d'Ed25519. Un format futur prendra `v2`.
- `os` : `windows`, `linux`, `macos`. `arch` : `x86_64`, `aarch64`. Une signature ne vaut donc que pour un
  binaire, une version et une cible. Le binaire macOS universel a deux signatures, une par architecture.
- L'agent compose le message avec la version de l'ordre et **sa propre** cible, jamais une cible reçue.
- La signature transportée s'écrit `v1:` suivi des 64 octets en hexadécimal (champ `signature` d'`AgentUpdate`,
  déjà présent dans le protocole : aucun changement de protocole).

Dans `manifest.json`, chaque binaire de mise à jour porte `update_signatures`, par exemple
`{"linux/x86_64": "v1:…"}`. Les paquets `.deb` et `.rpm` ne servent jamais à une mise à jour automatique :
ils ne portent pas cette signature.

### 2. Vérification par l'agent

Elle a lieu **avant le téléchargement** : tous les champs signés sont dans l'ordre. Le fichier reçu doit
ensuite avoir la taille et le SHA-256 signés. Une signature absente, illisible, d'une autre clé, d'une autre
version ou d'une autre cible donne `Rejected` avec un motif lisible, une ligne au journal de l'agent, et rien
d'autre ne bouge. Le retour arrière local (ADR 0007) remet l'ancien binaire déjà présent sur le poste : il ne
demande pas de signature.

### 3. Clés publiques

`crates/agent/update-keys.txt` est compilé dans l'agent : une clé par ligne (`<nom> <32 octets en hexadécimal>`),
toutes acceptées. La release attend **deux clés** :

- `courante` : sa clé privée signe au tag, en CI ;
- `secours` : sa clé privée ne va **jamais** en CI ; elle reste hors ligne et sert si la première est perdue
  ou doit être retirée.

Le fichier contient ces deux clés publiques, créées par un humain hors du dépôt avec `keygen` (§ 4).

**Changer de clé (rotation prévue).**
1. Ajouter la nouvelle clé publique au fichier. Publier cette version, signée par la clé courante : c'est la
   **version charnière**.
2. Attendre que le parc l'ait installée (console, *Mises à jour d'agent*).
3. Remplacer le secret de CI par la nouvelle clé privée. Retirer l'ancienne clé publique à la version suivante.

Garder la version charnière publiée : un poste longtemps éteint passe d'abord par elle, puis par la dernière.

**Retirer une clé (perdue ou qui n'est plus de confiance).**
1. Retirer le secret de CI, puis retirer la clé publique du fichier et y ajouter une nouvelle clé de secours.
2. Signer cette version avec la clé de secours, sur un poste de confiance (`sign-update.mjs sign`).
3. Lancer la campagne sur tout le parc. Un poste accepte encore l'ancienne clé **jusqu'à** cette mise à jour.

### 4. Clé privée et secret de CI

- `node tools/release/sign-update.mjs keygen --out <fichier neuf>` crée la clé, l'écrit en 0600 et n'affiche
  que la clé publique. Il refuse d'écraser un fichier.
- Secret Sève du dépôt, usage **`livraison`** : `RMM_AGENT_UPDATE_SIGNING_KEY`, contenu du fichier de la clé
  `courante` (une ligne), déposé. Pour le remplacer lors d'une rotation, par l'entrée standard :
  `seve secrets set projet-rmm RMM_AGENT_UPDATE_SIGNING_KEY --usage livraison < <fichier>`.
- La clé se lit dans cette variable ou dans un fichier (`--key-file`), jamais en argument (S11).
- La signature se fait dans une étape à part, après la construction de l'image, ses gardes et le contrôle des
  fichiers extraits (`verifier-dist.mjs`), avant les empreintes, l'artefact et les releases. Seuls les
  jobs du tag et de la demande citent le secret (issue #50).
- Au tag : sans le secret, ou si sa clé publique n'est pas dans `update-keys.txt`, le run **échoue** avant la
  release Sève. À la demande sans secret : construction verte, manifeste sans `update_signatures`,
  non publiable.

## Ce que cela protège, et ce que cela ne protège pas

**Protège** : un agent n'installe automatiquement qu'un binaire signé par une clé qu'il connaît, pour sa
version annoncée et sa cible. Le serveur, sa base, le dépôt des binaires, un miroir de téléchargement ou le
compte d'administration d'une instance ne suffisent plus à eux seuls à fournir un binaire accepté.

**Ne protège pas** :
- **d'une CI compromise** : la clé y est présente, qui contrôle le run de livraison ou le code intégré dans
  `main` peut obtenir une signature valable. Seule une clé tenue hors de la CI changerait cela ;
- d'un poste de l'équipe compromis, puisque la clé y est partagée. Plus elle a de copies, plus il faut être
  prêt à la retirer ;
- du choix de la version : une version antérieure signée reste acceptée. C'est voulu, pour qu'une campagne
  puisse revenir en arrière ;
- de la **première installation** : elle garde ses propres contrôles (Authenticode, certificat macOS,
  SHA256SUMS) ;
- des autres ordres du serveur (scripts, paquets, prise en main) : cette signature ne couvre que l'agent.

## Transport par le serveur

La signature va de la publication à l'ordre envoyé par le catalogue `rmm.agent_releases`. Migration
`0034_signature_mises_a_jour` (accord du commanditaire, 25/12/2026), additive et sans réécriture de la
table :

```sql
ALTER TABLE rmm.agent_releases
    ADD COLUMN update_signature text
        CHECK (update_signature IS NULL OR char_length(update_signature) <= 200);
```

- `NULL` : version publiée avant ce changement ou sans signature, `.deb`, `.rpm`, APK. Retour : `DROP COLUMN`.
- `PUT /agent-releases` prend un paramètre facultatif `signature`. Une valeur mal formée, ou posée sur un
  paquet ou un APK, est refusée (`400`). Les versions la rendent dans `update_signature`, toujours présent.
- Le planificateur la joint telle quelle à l'ordre. **Le serveur la transporte, il ne la vérifie pas** : il
  n'a pas les clés publiques d'un agent compilé par un tiers, et c'est à l'agent de décider.
- `publish-agents.mjs` l'envoie et la relit dans la réponse. Il refuse de publier vers un serveur qui ne la
  transmet pas, et signale une version déjà publiée sans elle (la retirer, puis relancer).
- Aucune donnée d'organisation : la table reste celle de l'instance (exception C3 inchangée).

Écarté : ranger la signature dans les notes de version (champ affiché, modifiable par l'usage) ou dans un
fichier à côté du binaire (deuxième source de vérité, hors sauvegarde de la base).

## Passage du parc existant

Un agent installé avant ce changement ignore la signature : il accepte une version signée comme une autre. Un
agent qui vérifie exige une signature. Aucun poste ne reste bloqué si l'ordre est respecté :

1. **Serveur** : migration et transport déployés. Les anciens agents ignorent le champ.
2. **Clés** : fait. Les deux clés publiques sont dans `update-keys.txt`, le secret de CI est déposé.
3. **CI** : tag. Les binaires sont signés, `publish-agents.mjs` refuse un binaire sans signature valable.
4. **Agents** : campagne vers cette version, par petits lots d'abord. Les anciens agents l'installent sans
   vérifier ; à partir d'elle, chaque mise à jour est vérifiée.
5. **Preuve avant de généraliser** : sur un poste de test de chaque système, une deuxième mise à jour, d'un
   agent qui vérifie vers une autre version signée.

**Retour arrière.**
- *Automatique, sur le poste* : inchangé, sans signature.
- *Du parc vers une version d'avant ce changement* : ces binaires peuvent être signés après coup, sans être
  modifiés (`sign-update.mjs sign` sur leur `manifest.json`). La version remise ne vérifie plus rien, comme
  avant. Une version déjà publiée sans signature se retire puis se republie.
- *Du serveur* : revenir à un serveur qui n'envoie pas la signature n'abîme aucun poste. Les agents qui
  vérifient refusent les mises à jour (`Rejected`) et restent en service, joignables, jusqu'au retour du
  serveur à jour.
- *Dernier recours* : réinstaller l'agent sur le poste, comme à la première installation.

## Auto-hébergement et agents compilés par un tiers

- **Instance auto-hébergée, agents officiels** (`publish-agents.mjs --from-public`) : rien à faire. Les
  signatures viennent avec `manifest.json`. Mettre à jour le serveur d'abord, comme toujours.
- **Agent compilé soi-même** : créer sa clé (`keygen`), remplacer le contenu d'`update-keys.txt`, construire,
  signer (`sign`), publier depuis le même dépôt. Le script vérifie avec les clés de **ce** fichier.
- **Construction sans clé** : elle réussit, mais l'agent **n'annonce pas** l'auto-mise à jour (la console le
  marque « non pris en charge » dans une campagne), le dit au journal à chaque démarrage et refuse tout ordre
  de mise à jour. Il n'existe **aucune option** pour accepter un binaire non signé : ni configuration, ni
  variable d'environnement, ni réglage du serveur.
- Passer des agents officiels à ses propres agents, ou l'inverse, demande une réinstallation, ou une version
  charnière qui contient les deux clés.

## Systèmes

| Système | Signature détachée | Remarque |
|---|---|---|
| Windows | oui, `x86_64` et `aarch64` | S'ajoute à Authenticode ; calculée après lui, sur l'exe livré. |
| Linux | oui, binaire nu, `x86_64` et `aarch64` | Première signature de l'agent Linux. `.deb` et `.rpm` non couverts : jamais utilisés par une campagne. |
| macOS | oui, binaire universel, une signature par architecture | S'ajoute au certificat interne. |
| Android | **non** | Le système refuse lui-même une mise à jour d'APK signée par une autre clé que celle de l'application installée ; l'APK porte sa version, et le système refuse une version plus ancienne. L'installation passe par lui, pas par la bascule de l'ADR 0007. `publish-agents.mjs` exige déjà l'APK de production. |

## Vérification

- Agent : signature absente, illisible, fausse, d'une autre clé, d'une autre version, d'une autre cible ;
  mise à jour normale ; clé de secours ; agent sans clé. Clés jetables créées par les tests.
- Serveur : version existante sans signature après la migration, version signée transmise telle quelle, ordre
  sans signature refusé par un agent qui vérifie (il reste connecté et accepte ensuite une version signée),
  version signée installée par un agent qui ne vérifie pas (`SignaturePolicy::Disabled` joue l'ancien agent ;
  aucun ancien binaire réel n'est lancé par les tests).
- Outils : mêmes cas côté publication, droits du fichier de clé, clé privée absente de toute sortie, et un
  message de référence commun aux deux implémentations (Rust et Node) pour que le format ne diverge pas.
- Paquet de livraison (`paquet-livraison.mjs`) : signatures vérifiées hors ligne avec les clés publiques des
  sources du paquet ; absente ou non valable, le paquet est refusé.
- **Signature au tag avec le vrai secret** (26 décembre 2026) : le tag `v0.17.25` (commit `5c916266`) a produit
  les agents Windows (run Sève `r_s53e5ga3sfd8ydn2`), Linux (`r_0scp1sqokju9ikff`) et macOS
  (`r_l2ukwkzpar3poq5j`) signés par la clé `courante`.
- **Pas encore éprouvé** : la mise à jour d'un vrai poste vers la 0.17.25, puis, à partir d'elle, une mise à jour
  vérifiée vers une autre version signée (§ « Passage du parc existant », point 5).
