# Inventaire des composants et SBOM par artefact

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-INV-001 |
| Révision / date | 0.2 — 25 décembre 2026 |
| État | Inventaire relevé sur une version publiée, prise comme échantillon ; méthode de SBOM **retenue** (§ 2), pas encore branchée sur la livraison |
| Version relevée | 0.17.20, tag `v0.17.20`, commit `ff711e80a800e60baa1b3e98e8475f042e26a7f0` |
| Chantier | [#74](https://github.com/pulsemyit/Palmi/issues/74) |

## 1. Objet et limites

Ce document dit ce que contient chaque artefact livré du périmètre retenu ([document 16](16-perimetre-et-applicabilite.md),
D-01 option A) : l'agent Windows x86_64 et les quatre images de l'installation auto-hébergée. Il s'appuie sur les
artefacts publiés de la version 0.17.20, et non sur la seule lecture des verrous.

**0.17.20 n'est pas la version candidate.** Aucune version n'est gelée ; le champ `candidate` du
[manifeste](13-manifeste-evaluation.json) reste vide. L'inventaire est à refaire sur la version gelée, avec la
même méthode (§ 3) : une mise à jour de dépendance suffit à le périmer.

Les données sont dans [`inventaire/`](inventaire/) : [`artefacts.json`](inventaire/artefacts.json) identifie chaque
artefact par son empreinte et renvoie à sa table, une ligne par composant (portée, version, licence, source,
empreinte, preuve, justification).

| Artefact | Identité | SHA-256 | Construction |
| --- | --- | --- | --- |
| Agent Windows x86_64 | `rmm-agent.exe`, 5 507 888 octets | `a80fc292c0ca7d53ac5494a2dc352ff6a0bc390d2875e913ef7c36f223913866` (fichier signé) | Run Sève `r_oi9zxksjl9fob9gv`, tag `v0.17.20` |
| Serveur, linux/amd64 | `rmm-server:v0.17.20` | `fca708f91bf17780ec7998dce3c2fba2b7e40881b17e90b0ed6989728a628dee` (manifeste OCI) | Run Sève `r_ejhp0cqdspwzyi8a` |
| Console, linux/amd64 | `rmm-console:v0.17.20` | `14feacb00c4a86e70c14bfada693a7ab983103838d9e219cb473eb6004ccbeab` (manifeste OCI) | Run Sève `r_ejhp0cqdspwzyi8a` |
| Caddy, linux/amd64 | `rmm-caddy:v0.17.20` | `964e7328aba50eb6a2976c69336160c702606a7afe4d8538966b8d8fce4ad784` (manifeste OCI) | Run Sève `r_ejhp0cqdspwzyi8a` |
| PostgreSQL, linux/amd64 | `postgres:17.12-trixie` | `e711be2c7ff64c9eb8883fc87571621be6caa2f943d825a49e5d20ac5b0221d7` (manifeste OCI) | Image tierce, non construite par le projet |

Les images du projet sont celles du registre public, que `deploy/install.sh` télécharge. L'empreinte de l'agent est
celle du fichier `SHA256SUMS` de la version publiée ; les trois empreintes d'images figurent dans le journal du run
qui les a poussées.

## 2. Format et génération des SBOM

**Méthode retenue par l'éditeur le 24 décembre 2026 : option A, au format CycloneDX.** Le relevé se fait à la
construction et une analyse de l'image le complète ; les programmes soumis à l'évaluation ne changent pas.

Ce qui existe : `tools/cspn/inventaire.mjs` tire la SBOM d'une table, la contrôle et compare la table à un artefact.
Ce qui reste à développer : le relevé automatique, la fusion en une table par artefact et le branchement sur la
livraison. Les outils exacts et leurs versions seront figés à ce moment-là, avec une décision d'architecture. Le format
reste à présenter au laboratoire ([document 10](10-configuration-et-livraison.md), § 5) ; l'outil émet aussi du SPDX
si celui-ci le demande. Les comparaisons qui ont mené à ce choix suivent.

### Format

| | CycloneDX | SPDX |
| --- | --- | --- |
| Version émise par l'outil | 1.6 (1.7 publiée) | 2.3 (3.0.1 publiée) |
| Portée d'un composant | Champ `scope` : requis ou exclu | Relations `CONTAINS`, `BUILD_DEPENDENCY_OF`, `TEST_DEPENDENCY_OF` : construction et tests distingués |
| Avis de sécurité | VEX dans le même format | Document séparé |
| Licences | Expression SPDX | Expression SPDX, avec licence déclarée et licence conclue |
| Générateurs utiles ici | `cargo-cyclonedx`, `cargo-sbom`, `pnpm sbom`, `cyclonedx-gomod`, Syft, Trivy | `cargo-sbom`, `pnpm sbom`, Syft, Trivy |

**Retenu : CycloneDX**, pour ses générateurs dans les trois chaînes du projet et pour joindre l'analyse
d'atteignabilité (VEX) à la SBOM.

### Générateur

Versions publiées au 24 décembre 2026.

| Option | Principe | Avantages | Limites |
| --- | --- | --- | --- |
| **A — Graphe résolu à la construction, plus scan de l'image** (retenue) | `cargo tree` ou `cargo-cyclonedx` 0.5.10 par binaire, cible et fonctionnalités ; `pnpm sbom` (pnpm 11, déjà épinglé) ; informations de modules du binaire Go ; Syft 1.58.0 ou Trivy 0.77.0 pour les paquets système | Exact pour Rust (§ 5) ; binaires inchangés ; peut partager les relevés de licences de la PR [#258](https://github.com/pulsemyit/Palmi/pull/258) | Plusieurs sources à fusionner ; C/C++ et environnements d'exécution restent déclarés à la main |
| B — Liste inscrite dans le binaire Rust | `cargo-auditable` 0.7.8 à la compilation, puis un seul scanner | La preuve voyage avec le binaire | Modifie le binaire évalué ; compatibilité avec `cargo-xwin` à prouver ; ne couvre ni le C/C++ ni le code du navigateur |
| C — Scanner seul sur l'artefact final | Syft ou Trivy | Rien à changer dans la construction | Inexact ici, voir ci-dessous |

L'option C a été mesurée sur les rapports Trivy du run qui a publié les images :

- `rmm-server` : 14 paquets Debian et **aucun** des crates Rust : le binaire ne porte pas de liste de dépendances, et
  Trivy ne lit que celle de `cargo-auditable` ;
- `rmm-console` : les paquets restés dans `node_modules`, mais pas ceux fondus dans les fichiers JavaScript ;
- `rmm-caddy` : complet, le binaire Go portant la liste de ses modules.

## 3. Méthode de relevé

| Écosystème | Source de vérité | Contre-épreuve |
| --- | --- | --- |
| Rust | Crates compilés, lus dans le journal de construction de l'artefact ; portée donnée par `cargo tree` pour la même cible (dépendances normales sans macros procédurales : exécution ; le reste : construction) | Chemins de sources restés dans le binaire |
| C et C++ liés | Sources contenues dans les crates `ring` et `openh264-sys2` | Marques propres à chaque composant dans le binaire |
| CRT et SDK Microsoft | Versions figées dans `build/agent-windows/Dockerfile` | Table des DLL importées et marques de la CRT dans l'exécutable |
| Go | Liste des modules inscrite dans le binaire | `go.mod` du projet |
| JavaScript, côté serveur | `node_modules` de l'image, cartes de source et scripts empaquetés | `pnpm-lock.yaml` |
| JavaScript, côté navigateur | Reconstruction du même commit avec cartes de source | Noms et empreintes des fichiers de l'image |
| Paquets Debian et Alpine | Base de paquets de l'image, champ `Static-Built-Using` compris | Même lecture après extraction de l'image |
| Node.js | Versions lues dans les sources de Node 24.24.0 | Table `process.versions` inscrite dans le binaire |

Chaque ligne porte le niveau de preuve obtenu :

| Preuve | Sens |
| --- | --- |
| `constate` | Vu dans l'artefact lui-même ou, pour la portée construction, dans l'image de construction épinglée |
| `compile` | Lu dans le journal de construction de l'artefact, ou dans une reconstruction du même commit aux fichiers identiques |
| `resolu` | Déduit du verrou ou du graphe, non vu |
| `lu` | Lu dans un fichier de construction, une source amont ou le journal d'un autre run du même commit |

Et une portée : `execution`, `construction`, `tests`, ou `non-embarque` avec sa raison. La portée `tests` est une borne
supérieure : pour Rust comme pour npm, elle vient de la fermeture du verrou, toutes plateformes confondues, et non d'un
relevé de compilation des tests. Le partage npm entre construction et tests suit la même fermeture.

Contrôles rejouables :

```sh
node tools/cspn/inventaire.mjs --check                                        # tables et SBOM cohérentes
node tools/cspn/inventaire.mjs comparer agent-windows-x86_64 rmm-agent.exe     # inventaire contre artefact réel
node tools/cspn/inventaire.mjs comparer rmm-server-linux-amd64 <racine d'image extraite>
node tools/cspn/inventaire.mjs sbom rmm-server-linux-amd64 cyclonedx           # ou spdx
```

`comparer` échoue si l'artefact contient un composant absent de la portée `execution`. `--check` est rejoué par le
job `dossier-cspn` de la CI. Aucun de ces contrôles n'est branché sur la livraison : une nouvelle version ne met
pas l'inventaire à jour.

## 4. Contenu par artefact

| Artefact | Table | Exécution | dont vus dans l'artefact | Construction | Tests | Non embarqués |
| --- | --- | --- | --- | --- | --- | --- |
| Agent Windows x86_64 | [`agent-windows-x86_64.tsv`](inventaire/v0.17.20/agent-windows-x86_64.tsv) | 125 | 57 | 259 | 32 | 276 |
| Serveur | [`rmm-server-linux-amd64.tsv`](inventaire/v0.17.20/rmm-server-linux-amd64.tsv) | 263 | 125 | 234 | 98 | 75 |
| Console | [`rmm-console-linux-amd64.tsv`](inventaire/v0.17.20/rmm-console-linux-amd64.tsv) | 151 | 125 | 758 | 224 | 167 |
| Caddy | [`rmm-caddy-linux-amd64.tsv`](inventaire/v0.17.20/rmm-caddy-linux-amd64.tsv) | 198 | 198 | 37 | 0 | 4 |
| PostgreSQL | [`postgres-linux-amd64.tsv`](inventaire/v0.17.20/postgres-linux-amd64.tsv) | 219 | 219 | 0 | 0 | 0 |

Les crates du projet (`rmm-*`) sont comptés. Construction et tests ne sont pas livrés ; ils sont inventoriés parce
qu'ils influencent le résultat.

### Composants natifs et environnements d'exécution

| Artefact | Composant | Version | Origine |
| --- | --- | --- | --- |
| Agent, serveur | Bibliothèque standard Rust | 1.99.1 (`58cf8f9c`) | `rust-toolchain.toml` |
| Agent, serveur | C et assembleur de `ring` (dérivés de BoringSSL et de CRYPTOGAMS) | 0.17.14 | Sources du crate ; aucune version BoringSSL distincte n'est publiée |
| Agent | CRT Microsoft et Universal CRT, liées statiquement | CRT 14.44.17.14, SDK 10.0.26100 | Téléchargées par `cargo-xwin` à la construction |
| Serveur | OpenH264 (Cisco, C++) | 2.7.0 (`1bca6231`) | Sources du crate `openh264-sys2` 0.9.10, sans `nasm` ; sert au seul dépannage visuel par IA, fonction exclue du périmètre |
| Serveur, console | Images distroless `cc-debian13` et `nodejs24-debian13` | 14 paquets Debian chacune | Épinglées par empreinte |
| Console | Node.js et ses bibliothèques incluses (OpenSSL, V8, ICU, libuv, SQLite, undici…) | 24.24.0 | Image distroless ; détail dans la table |
| Caddy | Caddy et ses modules, Go | 2.11.9, Go 1.27.5 | Compilé par le projet, sans cgo, depuis `deploy/compose/caddy/build` |
| Caddy | Alpine | 3.24.4 | Image de base ; son binaire `caddy` est remplacé |
| PostgreSQL | PostgreSQL et paquets Debian ; `gosu` ; `sqv`, qui lie statiquement des crates Rust de Debian | 17.12 ; 1.20 ; 1.3.0 | Image officielle |

L'agent importe 22 DLL, toutes fournies par Windows ; aucune DLL de la CRT n'est à installer. `rmm-server` n'est
lié dynamiquement qu'à la bibliothèque C, à la bibliothèque mathématique et aux bibliothèques d'exécution de GCC.
La bibliothèque OpenSSL présente dans son image n'est pas utilisée par le binaire : le TLS du serveur passe par
`rustls` et `ring`.

### Modifications locales

| Écosystème | Constat |
| --- | --- |
| Rust | Aucune section `[patch]`, aucune dépendance Git ni crate copié : tout vient de crates.io, avec l'empreinte du verrou |
| npm | Aucun correctif local ; deux versions imposées dans `pnpm-workspace.yaml` (`cross-spawn` 7.1.2, `tar` 8), motifs écrits sur place |
| Go | Aucun `replace` dans `go.mod` ; le `main.go` du projet ne fait que choisir les modules de Caddy |
| Données | Polices Geist renommées, contenu inchangé (`NOTICE`) |
| Images de base | Aucun paquet ajouté aux images finales. Caddy : les cinq couches de l'image de base, plus le binaire et le `Caddyfile` |

### Non embarqué

Un verrou contient plus que les artefacts. Chaque ligne `non-embarque` porte sa raison :

| Artefact | Raison | Composants |
| --- | --- | --- |
| Agent Windows x86_64 | Compilé pour rmm-server seulement | 152 |
| Agent Windows x86_64 | Autre agent ou autre cible (Linux, macOS, Android, arm64) | 95 |
| Agent Windows x86_64 | Dépendance facultative inscrite au verrou, jamais activée | 28 |
| Agent Windows x86_64 | Tests de l'agent Android | 1 |
| Serveur | Autre agent ou autre cible (Linux, macOS, Android, arm64) | 30 |
| Serveur | Dépendance facultative inscrite au verrou, jamais activée | 28 |
| Serveur | Compilé pour l'agent Windows x86_64 seulement | 16 |
| Serveur | Tests de l'agent Android | 1 |
| Console | Binaire facultatif d'une autre plateforme, non installé | 165 |
| Console | Présent dans les sources de Node.js ; ni version ni fonction de cette bibliothèque dans le binaire livré | 2 |
| Caddy | Au go.mod, absent des modules inscrits dans le binaire | 4 |

`rsa`, `libsqlite3-sys`, `sqlx-mysql` et `sqlx-sqlite` sont dans `Cargo.lock` mais n'ont été compilés pour aucun
des deux binaires. OpenSSL et AWS-LC sont absents de `Cargo.lock`.

## 5. Contrôle d'échantillon

Contrôle fait le 24 décembre 2026 sur les fichiers dont l'empreinte est au § 1.

| Contrôle | Résultat |
| --- | --- |
| Agent : graphe Cargo et journal de construction | 138 crates de part et d'autre, aucun écart |
| Serveur : graphe Cargo et journal du run qui a publié l'image | 273 crates de part et d'autre, aucun écart |
| Crates visibles dans les binaires | 51 dans l'agent, 102 dans le serveur ; tous en portée `execution` |
| Dépendances facultatives déclarées non compilées | Aucune trace de `rsa`, `libsqlite3-sys`, SQLite, `sqlx-mysql`, `sqlx-sqlite`, `x11rb` ni AWS-LC dans les deux binaires Rust |
| Composants propres à un seul binaire | OpenH264 dans le serveur, absent de l'agent ; `jpeg-encoder` dans l'agent, absent du serveur |
| Caddy : modules inscrits dans le binaire | 164 modules, tous inventoriés ; 4 modules du `go.mod` non compilés |
| PostgreSQL | Le premier relevé omettait les crates liés dans `sqv` ; `comparer` les a signalés, la table et l'outil ont été complétés |
| Console, côté serveur | 88 paquets npm, tous inventoriés. L'un d'eux, la collection d'icônes `@iconify-json/material-symbols` 1.2.101, est fondu dans un fichier sans carte de source : `comparer` ne le voit pas, il a été trouvé en ouvrant l'image et confirmé icône par icône |
| Console, côté navigateur | 54 paquets npm. La reconstruction du même commit redonne 148 des 149 fichiers de l'image à l'octet près ; le dernier, le point d'entrée, ne diffère que par deux clés de cache des traductions du projet |
| Console, Node.js | La table des versions inscrite dans le binaire a révélé trois bibliothèques oubliées du premier relevé (`simdutf`, `nbytes`, `ncrypto`), ajoutées |
| SBOM | Les dix fichiers (cinq artefacts, deux formats) respectent les schémas officiels CycloneDX 1.6 et SPDX 2.3 |

Un crate sans chemin de source dans le binaire, ou un paquet fondu sans carte de source, ne laisse pas de trace : la
comparaison prouve la présence, pas l'absence. Pour Rust, l'absence repose sur le journal de construction.

## 6. Maintenance amont

[`maintenance.tsv`](inventaire/v0.17.20/maintenance.tsv) donne, pour 562 composants (crates compilés, modules Go, paquets
npm livrés), la version utilisée et sa date de publication, relevées sur deps.dev le 24 décembre 2026.

Aucun correctif de sécurité n'est appliqué localement : une correction passe par la montée de version du composant.
Le suivi des versions amont est tenu hors du dépôt, comme les résultats du § 7.

## 7. Recherche d'avis de sécurité

| Champ | Valeur |
| --- | --- |
| Date | 24 décembre 2026 |
| Source | Base OSV (`api.osv.dev`), qui reprend RustSec, GitHub, Go, Debian et Alpine ; rapports Trivy du run de publication |
| Périmètre | Crates compilés, paquets npm du serveur et du navigateur, modules Go, paquets Debian et Alpine des cinq artefacts |
| Non couvert | C/C++ de `ring` et d'OpenH264, CRT Microsoft, bibliothèques incluses dans Node.js (suivies par les versions de Node.js) : pas de paquet correspondant dans OSV |
| Atteignabilité | Binaires Go : fonctions visées recherchées dans le binaire, puis lecture de la configuration livrée. Autres composants : lecture de l'avis et de la configuration. Aucun graphe d'appels n'a été calculé |

**Les résultats ne sont pas dans ce dépôt**, qui est public : [SECURITY.md](../../../SECURITY.md) et le
[document 11](11-vulnerabilites-et-maintenance.md) s'appliquent. Ils sont remis à l'éditeur dans le bilan du chantier.
Cette recherche vaut pour sa date et ne remplace pas la veille, suivie par
[#1](https://github.com/pulsemyit/Palmi/issues/1) et [#41](https://github.com/pulsemyit/Palmi/issues/41).

Les exceptions de l'audit Rust restent celles de `.cargo/audit.toml`, avec leur date de réexamen ; elles portent sur
`rsa` et `libsqlite3-sys`, que ce relevé confirme absents des deux binaires.

**Règle de suivi, choix de l'éditeur du 25 décembre 2026 :** toute exception acceptée provisoirement est suivie par une
personne nommée et réexaminée tous les 90 jours. Responsable désigné, nom à compléter.

## 8. Ce qui reste à faire

| Sujet | État |
| --- | --- |
| Production des SBOM à chaque version | Méthode retenue (§ 2) ; relevé automatique et branchement sur la livraison à développer |
| Inventaire de la version candidate | À refaire au gel |
| Textes de licence et notices | PR [#258](https://github.com/pulsemyit/Palmi/pull/258), non intégrée ; les licences des tables viennent des métadonnées, et « non relevée » signale une absence |
| Origine attestée des constructions | [#75](https://github.com/pulsemyit/Palmi/issues/75) ; état de la chaîne : [document 10](10-configuration-et-livraison.md), § 2 |
| Portée `tests` | Borne supérieure (§ 3) ; un relevé exact demande le journal de compilation des tests |
| Relevé automatique | Les tables ont été relevées une fois, à la main et par scripts jetables ; seuls le contrôle, la comparaison et la SBOM sont outillés dans le dépôt |
| Outils installés par `cargo install` ou intégrés à la CI | Le composant est inventorié, pas ses propres dépendances |

### Conservation

**Choix de l'éditeur, le 25 décembre 2026 : dans la CI, comme aujourd'hui**, sans nouvel espace de stockage. Il porte
sur les versions construites, leurs SBOM et les rapports de recherche d'avis. État vérifié ce jour-là pour 0.17.20 :

| Pièce | Où | Durée |
| --- | --- | --- |
| Exécutable de l'agent (§ 1, même empreinte) | Release Sève `agent-windows-x86_64` | Sans expiration |
| Serveur, console et Caddy : archive construite du même commit par le run `images` | Releases Sève `rmm-server-linux-amd64`, `rmm-console-linux-amd64`, `rmm-caddy-linux-amd64` | Sans expiration |
| Artefact `agent-windows` du run de construction | Run Sève `r_oi9zxksjl9fob9gv` | 30 jours, jusqu'au 22 janvier 2027 |
| SBOM | Régénérées à l'octet depuis les tables du dépôt ; dans la CI quand leur production y sera branchée (§ 2) | Celle du dépôt |
| Rapports de recherche d'avis | Analyse Trivy dans les journaux des runs ; recherche OSV du § 7 à y déposer | Durée des journaux non vérifiée |
| Image PostgreSQL | Registre de son éditeur ; la CI ne la garde pas | Non maîtrisée |

Fonctionnement des releases : [release.md](../../exploitation/release.md), § 4.

**Hors du périmètre retenu, non inventoriés :** agent Windows aarch64, agents Linux, macOS et Android, images
linux/arm64 et page vitrine. **Outils de l'hôte non livrés :** Docker Engine, Compose, `git`, `age`, `ssh-keygen` et
OpenSSL, installés par l'exploitant ([document 6](06-installation-securisee.md)).
