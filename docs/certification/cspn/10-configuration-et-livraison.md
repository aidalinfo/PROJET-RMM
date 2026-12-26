# Gestion de configuration, construction et livraison

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-CM-001 |
| Révision / date | 0.3 — 25 décembre 2026 (DOS-10 / #75) |
| État | Chaîne relevée sur une version publiée ; outil de paquet disponible ; aucun candidat gelé |
| Révision examinée | `1b9b3d73` (après la 0.17.24) et les changements de #75 ; artefacts lus : 0.17.20, `ff711e80` |
| Pilote proposé | Responsable livraison, validation sécurité |

**Comment lire les preuves.** Chaque affirmation des § 2 et 9 porte l'un de ces trois mots :

- **Constaté** : vu le 24 décembre 2026 sur la version 0.17.20, dans un run Sève nommé, son journal ou le fichier
  publié. Ce n'est ni un essai du CESTI, ni une preuve signée.
- **Lu** : écrit dans le code du dépôt ou la documentation de Sève, pas observé en marche.
- **À prouver** : ne se déduit pas du dépôt ; le § 9 dit par qui.

La 0.17.20 est un **exemple de lecture**, pas la version candidate : le gel est une décision humaine (#83).

## 1. Identité de la configuration candidate

Une configuration candidate s'identifie par un ensemble : commit, étiquette de version, variantes, options de
compilation, empreinte des images et des binaires, migrations, configuration effective, dépendances et révision des
guides. La cohérence des numéros de version (`tools/release/version.mjs --check`) ne prouve ni le contenu des binaires
ni la réussite de leurs essais.

Le [manifeste d'évaluation](13-manifeste-evaluation.json) porte le candidat (`version`, `tag`, `source_commit`,
`artifacts`), vide tant qu'aucune version n'est gelée. Le **manifeste du paquet** (§ 10) porte, avec les mêmes noms de
champs, les empreintes de la livraison réellement remise.

`version`, `tag` et `source_commit` ne s'écrivent pas à la main : la commande `node tools/cspn/dossier.mjs --candidat`
les inscrit après avoir vérifié la version, le commit et l'étiquette, et refuse sans rien modifier au premier écart.
Changer de candidat demande de nommer celui qui est inscrit (`--remplace`) ; l'ancien reste dans
`replaced_candidates`. L'inscription revient au **responsable de livraison** (rôle du
[document 11](11-vulnerabilites-et-maintenance.md), à nommer par l'éditeur), depuis un clone de référence du dépôt GitHub
qui contient les étiquettes, avec ses accès existants. Elle désigne une version : elle ne vaut ni gel, ni attestation, ni
accord de publication. Procédure : [`release.md` § 6](../../exploitation/release.md). Aucun candidat n'est inscrit.

La configuration effective part du modèle expurgé
[`deploy/compose/.env.cspn.example`](../../../deploy/compose/.env.cspn.example). Pour chaque livraison, consigner
l'empreinte de ce modèle et de `docker-compose.yml`, les empreintes des quatre images et le résultat des contrôles
du [guide d'installation § 7](06-installation-securisee.md). Le modèle engagé ne porte aucune empreinte d'image
réelle : elles viennent du manifeste du paquet, sauf celle de PostgreSQL, image tierce fixée dans le dépôt.

## 2. État des lieux de la chaîne

### 2.1 D'où vient chaque artefact

Tous les runs ci-dessous portent sur le commit `ff711e80` et ont réussi (**constaté**, `seve proof ff711e80 --json`).
La vérification avant intégration de ce commit est le run `r_v2u3t6g0p25rt3dv` (`ci`, n° 1284). Les runs de livraison
sont de catégorie `delivery`.

| Artefact | Construit par | Run | Commit dans l'artefact | Signature | Publié où, pour combien de temps |
| --- | --- | --- | --- | --- | --- |
| Images rmm-server et rmm-console (registre) | `.seve/workflows/main.yml:45` et `:116`, `build/server/Dockerfile`, `build/console/Dockerfile` | `r_ejhp0cqdspwzyi8a` | Label `org.opencontainers.image.revision` = commit (constaté) | Aucune | Registres privé et public, étiquette immuable (lu, `main.yml:94-114`) |
| Image rmm-caddy (registre) | `main.yml:187`, `deploy/compose/caddy/Dockerfile` | même run | **Absent** (constaté sur la 0.17.20 et la 0.17.21) ; label ajouté par #75 (lu, `Dockerfile:160-167`), à constater sur la première version publiée après son intégration | Aucune | Registre public |
| Image rmm-landing (site public) | `main.yml:234`, `build/landing/Dockerfile` | même run | Même label (lu, `Dockerfile:22-27`) | Aucune | Registre privé seulement ; hors du périmètre proposé |
| Archives d'images, amd64 et arm64 | `images.yml:42`, `:106`, `:172` | `r_il10r0aaz5nh8p9h` | Comme ci-dessus | Aucune | Releases Sève privées, sans expiration |
| Agent Windows x86_64 et arm64 | `agent-windows.yml:47`, `build/agent-windows/Dockerfile` | `r_oi9zxksjl9fob9gv` | `manifest.json`, champ `commit` (constaté) | Azure Artifact Signing, horodatée ; vérifiée pendant la construction (constaté, § 2.3) | Releases Sève publiques, sans expiration |
| Agent macOS universel et archive | `agent-macos.yml:32`, `build/agent-macos/Dockerfile` | `r_71iuob8usafuj4ag` | idem | Certificat interne, sans Developer ID ni notarisation (constaté) | idem |
| Agent Android (APK) | `agent-android.yml:27`, `build/agent-android/Dockerfile` | `r_jkoc80ew34rqhvuv` | idem | Clé de production, un seul signataire attendu (constaté) | idem ; l'AAB n'est pas publié |
| Agent Linux (deb, rpm, binaire), amd64 et arm64 | `agent-linux.yml:23`, `build/agent-linux/Dockerfile` | `r_j7coau7unvkz2cem` | idem | **Aucune** : signature reportée (constaté, `"signed": false`) | idem |

Deux points à ne pas perdre de vue :

- **L'image du registre et l'archive de la release sont deux constructions du même commit.** Leurs empreintes
  diffèrent (constaté pour les trois images). Le paquet candidat doit dire laquelle est l'objet évalué (§ 11).
- Pour les trois images du registre, l'empreinte construite, analysée, poussée et relue sur le registre public est la
  même (constaté, journal du run et lecture du registre). Le registre ne dit pas quel run a poussé une image : ce lien
  vient du journal du run.

### 2.2 Entrées et contrôles avant publication

| Sujet | État | Niveau | Source |
| --- | --- | --- | --- |
| Dépendances | `Cargo.lock` (`--locked`) et `pnpm-lock.yaml` (`--frozen-lockfile`) engagés | Lu | `.seve/workflows/checks.yml`, `build/*/Dockerfile` |
| Images de base, frontend Docker, outils téléchargés | Figés par empreinte ; un contrôle statique refuse un retour en arrière | Lu ; contrôle exécuté à chaque vérification | `tools/entrees-figees.test.mjs` |
| SDK et CRT Microsoft (agent Windows) | Figés par version. Leur contenu est vérifié par `xwin` contre le manifeste de Microsoft, pas contre une empreinte du dépôt | Lu ; contrôle exécuté à chaque vérification | `build/agent-windows/Dockerfile` ; `tools/entrees-figees.test.mjs` |
| Paquets système du constructeur | Installés depuis les dépôts Debian au jour de la construction, version non figée. Inventoriés, avec les outils auxiliaires, pour la 0.17.20 ; à refaire au gel | Lu | `build/*/Dockerfile` (`apt-get install`) ; [document 19](19-inventaire-et-sbom.md) |
| Secrets de signature Windows | Montés dans une étape neuve, qui ne reçoit de la compilation que les binaires à signer (#291) | Lu, postérieur à la 0.17.20 ; contrôle exécuté à chaque vérification | `build/agent-windows/check-etape-secrets.sh`, `check-a-signer.sh` |
| Reproductibilité bit à bit | Non démontrée : voir les deux constructions du § 2.1 | Constaté | — |
| État partagé entre constructions | Aucun montage de cache BuildKit dans les Dockerfile livrés | Lu ; contrôle exécuté à chaque vérification | `tools/entrees-figees.test.mjs` |
| Vérification avant intégration | Format, clippy, tests Rust et console, étanchéité entre organisations, audits, secrets | Constaté pour `ff711e80`, étapes reprises comprises | `checks.yml` ; règles de reprise dans [`ci.md`](../../exploitation/ci.md) |
| Essai de démarrage des images serveur et console | Avant la publication au registre | Constaté | `main.yml:70`, `:140` |
| Agents | Contrôles dans l'image de construction (imports, architecture, signature d'essai) ; paquets Linux installés sur huit distributions ; aucune exécution sur un Windows ou un Mac réel | Lu | `build/agent-*/`, `agent-linux.yml:28-83` ; [`binaires-agent.md`](../../exploitation/binaires-agent.md) |
| Fichiers extraits de l'image de construction | Empreinte, version et commit comparés à `manifest.json`, sans condition, avant tout artefact et toute release | Lu : ajouté par #75. À constater dans le run de la première nuit après l'intégration (Windows, macOS, Linux), à la prochaine version pour Android et pour les releases | `tools/release/verifier-dist.mjs`, `tools/origine-livraison.test.mjs` |

### 2.3 Signatures de sortie : ce qui est vérifié, où et quand

Un booléen `signed` ne prouve rien par lui-même. Ici, il est écrit **après** une vérification cryptographique faite
dans l'image de construction, et la construction échoue si elle échoue.

| Agent | Outil et contrôle | Constaté | Si la signature manque au tag |
| --- | --- | --- | --- |
| Windows | `osslsigncode` : chaîne, éditeur attendu, horodatage (`build/agent-windows/verify.sh`, appelé par `finalize.sh:75`) ; la chaîne est aussi essayée à chaque construction avec une autorité jetable, refus compris | Journal de `r_oi9zxksjl9fob9gv`, pour les deux exécutables | Run rouge avant toute release (`agent-windows.yml:110`) |
| macOS | `rcodesign` : certificat attendu, identifiant, hardened runtime (`build/agent-macos/verify.sh`, appelé par `finalize.sh:129`) | Journal de `r_71iuob8usafuj4ag` | Run vert, binaire non signé et déclaré tel (politique de l'[ADR 0017](../../adr/0017-signature-agent-macos.md)) ; le paquet candidat l'écrit comme un manque |
| Android | `apksigner` : un seul signataire, certificat épinglé (`build/agent-android/package.sh:110`) | Journal de `r_jkoc80ew34rqhvuv` | Run rouge (`agent-android.yml:52`) |
| Linux | Aucun pour la signature de fichier (signature détachée de mise à jour depuis la 0.17.25, § 4) | — | Sans objet : signature reportée |

Ces vérifications ont été **lues dans les journaux**, pas refaites sur les fichiers publiés. L'outil du paquet les
refait hors de la CI (`paquet-livraison.mjs signatures`), sur un poste qui possède `osslsigncode`, `rcodesign` et
`apksigner` : à faire et à consigner sur le candidat. Un outil absent donne « non vérifiée », jamais « vérifiée ».

### 2.4 Vulnérabilités des images : ce qui bloque, ce qui informe

| Moment | Sévérité `CRITICAL` | Sévérité `HIGH` | Source |
| --- | --- | --- | --- |
| Publication au registre (montée de version sur `main`) | **Bloquant**, avant chaque envoi | Rapport, **non bloquant** | `main.yml:78-85`, `:147-154`, `:209-216`, `:262-269` ; `tools/trivy-bloquant.test.mjs` |
| Étiquette de version (archives d'images) | **Bloquant**, avant chaque release | Rapport, **non bloquant** | `images.yml:67-75`, `:133-141`, `:190-198` ; `tools/origine-livraison.test.mjs` |
| Chaque nuit et à la demande | **Informatif** | **Informatif** | `images.yml` (étape « Trivy (non bloquant) ») |
| `seve test` et vérification avant intégration | Aucune analyse d'image | Aucune analyse d'image | `checks.yml` |

- Constaté sur la 0.17.20 : les étapes bloquantes ont été exécutées, et non reprises, avant chaque envoi et chaque release, et ont réussi.
- Une `CRITICAL` **sans correctif** bloque aussi. L'arbitrage revient au commanditaire
  ([`release.md` § 2](../../exploitation/release.md)).
- Une analyse est reprise sans être rejouée si l'image et la base de vulnérabilités sont inchangées ; elle est refaite
  dès que la base change (lu, documentation de Sève).
- **Aucune politique n'est écrite pour les `HIGH`** : ni délai, ni responsable, ni registre d'exceptions (§ 11, #80).
- Les dépendances Rust et npm ont, elles, un audit bloquant à chaque vérification et une veille chaque nuit sans nouveau
  commit (`audit-quotidien.yml`, #41).

### 2.5 Constats de l'issue #75 qui ne tiennent plus

L'issue décrit la 0.9.0. Revérifié sur le code actuel :

| Constat d'origine | Aujourd'hui |
| --- | --- |
| Trivy informatif partout | Bloquant sur `CRITICAL` avant toute publication (§ 2.4) |
| Cache pnpm partagé entre constructions (#10) | Retiré, et refusé par un contrôle statique |
| `signed: true` déduit du seul changement d'empreinte du fichier (#39) | Vérification cryptographique obligatoire avant d'écrire `signed: true` |
| Outils et frontend Docker non figés (#40) | Figés par empreinte, le SDK Microsoft par version ; restent les paquets système (§ 2.2) |
| Clés de signature citées par des runs qui ne livrent pas (#50) | Citées par les seuls jobs de l'étiquette et de la demande (`tools/secrets-signature.test.mjs`) |
| Artefacts disponibles seulement 30 jours | Releases Sève sans expiration depuis, et paquet autonome (§ 10) |
| Signature Windows reportée | Faite par Azure Artifact Signing ([ADR 0032](../../adr/0032-signature-agent-windows-azure-artifact-signing.md)) |

Reste vrai : aucun candidat gelé, aucune provenance **signée**, agent Linux non signé, réglages de Sève non prouvés. Depuis la 0.17.25, les binaires de mise à jour Windows, Linux et macOS portent en plus une signature détachée (§ 4) ; elle n'est pas une provenance signée, et les paquets `.deb` et `.rpm` n'en portent pas.

## 3. Procédure de gel proposée

1. Choisir la branche et le SHA après résolution des issues retenues ; documenter les écarts acceptés.
2. Figer les systèmes et options du périmètre ; vérifier que les fonctions exclues sont réellement inactives.
3. Exécuter les contrôles Sève prévus par CLAUDE.md ; conserver les résultats complets, y compris les étapes réutilisées et les entrées qui justifient le cache.
4. Effectuer une nouvelle recherche de vulnérabilités au jour du gel ; aucun résultat ancien ne devient une veille actuelle par simple réemploi.
5. Construire depuis les sources approuvées, identifier le runner et les composants de build.
6. Signer les artefacts selon la politique approuvée, puis refaire la vérification hors de la CI (`paquet-livraison.mjs signatures`).
7. Inscrire la version et le commit dans le [manifeste d'évaluation](13-manifeste-evaluation.json) : par le responsable de livraison et par la commande du § 1, jamais à la main. Déposer les SBOM par cible et les fournitures cryptographiques de cette version, puis assembler le paquet avec `--candidat`.
8. Réinstaller depuis ce seul paquet sur le banc vierge, puis consigner les essais.
9. Faire valider le gel par le responsable produit et le responsable sécurité.
10. Transmettre au CESTI par le canal convenu, et l'empreinte de `SHA256SUMS` par un autre ; ne pas remplacer un fichier remis sans gestion de version.

Ce processus est à mettre en œuvre. Aucun de ces passages n'est considéré réussi par la seule présence de ce document.

## 4. Authenticité des agents et des mises à jour

La vérification faite pendant la construction (§ 2.3) porte sur les fichiers livrés, pas sur ce que contrôle un agent qui se met à jour. Au relevé du 25 décembre 2026, avant la 0.17.25, le contrôleur de mise à jour partagé par les agents Windows/Linux/macOS utilisait une politique de signature désactivée. Depuis la 0.17.25, il exige et vérifie avant le téléchargement une signature Ed25519 détachée, liée à la version, au système, à l'architecture, à la taille et au SHA-256 du binaire ([ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)). Il n'y a pas d'anti-retour de version : une version antérieure signée reste acceptée. La mise à jour d'un vrai poste vers la 0.17.25 n'a pas encore été essayée. Une signature native de distribution macOS ne constitue pas une vérification par ce contrôleur. Le traitement doit couvrir la signature du contenu et des métadonnées sensibles : produit, version, architecture, taille, empreinte et politique de retour arrière.

Distinguer les clés privées TLS du serveur, les identités applicatives Ed25519 du serveur et des agents, les clés de signature de livraison et les clés de sauvegarde. Définir provisionnement de la racine de confiance, rotation, révocation, perte et compromission. Android contrôle le nom de package, le signataire et l'augmentation du versionCode ; cette branche doit conserver sa spécification distincte, y compris le parcours Play où la mise à jour depuis la console est désactivée.

L'étape de signature doit être réservée aux sources approuvées et à un contexte de livraison autorisé. Les protections réelles contre un tag arbitraire, un runner non fiable ou un cache partagé ne se déduisent pas du YAML seul : voir le § 9. Les issues #10, #39, #40 et #50 sont closes ; #12 reste ouverte.

## 5. Dépendances et SBOM

L'inventaire doit distinguer composants du produit, composants de construction, composants de test et dépendances optionnelles absentes d'un artefact. Pour chaque artefact : nom/version, source, licence, relation, architecture, options et empreinte quand disponible.

Un premier inventaire de ce type existe pour la version 0.17.20 : [document 19](19-inventaire-et-sbom.md). Il porte sur
l'agent Windows x86_64 et les quatre images de l'installation auto-hébergée, fixe le format et la méthode de
génération des SBOM, et décrit le relevé à rejouer sur la version gelée. Il n'est pas branché sur la chaîne de livraison.

Produire une SBOM exploitable, au format CycloneDX retenu par l'éditeur et à présenter au laboratoire, depuis la construction effective. Ne pas renommer un export intégral de lockfile « SBOM exacte du produit ». Relier les avis à l'artefact concerné, analyser l'atteignabilité et conserver la justification des exceptions avec responsable et date de réexamen.

Les exceptions Rust existantes concernent des dépendances optionnelles et possèdent une garde de fonctionnalités ; cela constitue une mesure utile, pas une échéance de réévaluation. Les paquets de construction et les scripts d'installation doivent aussi être surveillés car ils influencent la livraison.

## 6. Archivage des preuves

| Pièce | Conservation proposée |
| --- | --- |
| Sources / patchs | Archive du SHA final (dans le paquet, § 10) et comparaison avec baseline auditée |
| Artefacts | Binaires et images exacts, copiés dans le paquet (§ 10) : ni artefact de run, ni adresse |
| Construction | Certificat Sève et empreintes des entrées (dans le paquet) ; journaux, runner et droits de signature à exporter par l'exploitant de Sève (§ 9) |
| Dépendances | SBOM par cible, résultats de veille datés, décisions d'exception |
| Tests | Rapports, commandes, paramètres expurgés, résultats et matériel du banc |
| Documentation | Révisions approuvées des guides et de la cible |
| Remise | Bordereau du paquet (`BORDEREAU.md`), rempli sur une copie : destinataire, date, canaux, accusé de réception |

Les versions construites, leurs SBOM et les rapports de recherche d'avis restent dans la CI (choix de l'éditeur, [document 19](19-inventaire-et-sbom.md), § 8). Le paquet s'assemble à partir de ces versions ; le lieu où garder un paquet remis reste à approuver. Pour les autres pièces aussi, la durée et le lieu de conservation seront approuvés en cohérence avec la maintenance et les engagements pris. Les preuves peuvent contenir des informations sensibles ; leur index public ne doit pas exposer secrets, données de clients ou détails d'une vulnérabilité non corrigée.

## 7. Changements, retours arrière et versions retirées

Chaque évolution ouvre une fiche d'impact : fichiers et composants changés, fonctions de sécurité, hypothèses, dépendances, interfaces, tests concernés, risques nouveaux et décision de réévaluation. Le CESTI/CCN est consulté selon la procédure applicable ; la version évaluée reste identifiable.

Le fonctionnement normal du produit peut continuer sur la branche principale. Seul le paquet approuvé constitue la référence de l'évaluation. Un correctif urgent doit être traité comme correctif de sécurité et analysé pour sa portée, sans attendre une démarche marketing.

**Retour arrière.** Une version livrée ne se remplace pas : une étiquette d'image et une release Sève sont immuables.
Revenir en arrière, c'est réinstaller une version antérieure **non retirée**. Côté serveur, les migrations ne se
défont pas : le retour passe par la restauration d'une sauvegarde
([`sauvegarde.md` § 8](../../exploitation/sauvegarde.md)). Côté agent, une campagne peut viser une version antérieure
([`binaires-agent.md` § 6](../../exploitation/binaires-agent.md)).

**Version retirée.** Elle s'inscrit dans `tools/release/versions-retirees.json` (date, motif public, remplaçante), puis
se retire du catalogue de chaque instance et de la page publique
([`release.md` § 7](../../exploitation/release.md)). Le registre bloque les outils du dépôt ; il n'efface pas les
copies déjà téléchargées et ne prévient personne : l'avis aux utilisateurs relève de
[11](11-vulnerabilites-et-maintenance.md).

## 8. Contrôle avant publication

Vérifier : aucune donnée secrète, identité/version exacte, origine des sources approuvées, signatures effectivement contrôlées (§ 2.3), avis de sécurité traités, guides correspondants, rollback de récupération éprouvé, diffusion limitée aux artefacts autorisés. La communication décrit les fonctions et versions réellement couvertes ; aucun logo ni statut ANSSI anticipé.

## 9. Ce qui reste à prouver, et par qui

Rien de ce tableau ne se déduit du dépôt. Aucun de ces essais n'a été tenté pendant #75.

| À prouver | Ce qui est lu aujourd'hui | Preuve attendue | Par qui |
| --- | --- | --- | --- |
| Une source non autorisée (branche, étiquette hors de `main`) ne reçoit aucune clé et ne livre rien (TEST-36) | Règle décrite dans [`ci.md` § 5](../../exploitation/ci.md) ; runs de branche en `untrusted` constatés à cette occasion | Essai avec des valeurs factices, dans un espace prévu pour cela ; export de la configuration | Exploitant de Sève |
| Qui peut lancer un run de livraison, poser une étiquette, écrire sur `main`, lire ou changer un secret | — | Export daté des droits, des secrets (noms et usages seulement) et des règles de protection | Exploitant de Sève ; propriétaire du dépôt GitHub |
| Quel runner a construit chaque artefact, son isolation et son administration | Labels demandés par les workflows (`[linux, docker, amd64]`) | Inventaire des runners, versions, isolation, comptes d'administration | Exploitant de Sève |
| Confiance accordée aux étapes reprises d'un run à l'autre | Règle décrite par la documentation de Sève | Réglage effectif, et reconstruction du candidat sans reprise comparée à la livraison | Exploitant de Sève |
| Conservation des journaux et des preuves de run au-delà de la remise | Artefacts de run : 30 jours ; releases : sans expiration | Durée de conservation des journaux et du certificat de commit, ou archivage au gel | Exploitant de Sève ; responsable livraison |
| Droits d'écriture sur les registres d'images, immuabilité côté registre | Étiquette refusée si elle existe déjà (étape de publication) | Réglage du registre, liste des clés | Exploitant du registre |
| Garde et rotation des clés de signature | ADR 0017, 0020 et 0032 | Procédure et registre des accès (#70, #80) | Responsable sécurité |
| Signatures refaites sur les fichiers remis | Journaux de construction | Sortie de `paquet-livraison.mjs signatures` sur le candidat, tous outils présents | Responsable livraison |
| Installation depuis le seul paquet, sur un banc vierge | — | Compte rendu d'essai (#79) | Personne extérieure à l'équipe |

## 10. Paquet de livraison

`tools/release/paquet-livraison.mjs` assemble puis vérifie un dossier **autonome** : tout y est copié, rien n'y dépend
d'une adresse. Procédure d'exploitation : [`release.md` § 6](../../exploitation/release.md).

| Pièce | Contenu | Contrôle |
| --- | --- | --- |
| `releases/<canal>/` | Fichiers des agents ou archives d'images, et la fiche de la release Sève | Empreinte et taille de chaque fichier, version, commit, signature déclarée |
| `images/<nom>/` | Image du registre, copiée sans changer son empreinte, et son origine | Empreinte recalculée depuis le contenu, étiquette, plateforme, commit |
| `preuves/seve-proof.json` | Certificat Sève du commit | Même commit ; chaque run de livraison cité est réussi et `delivery` |
| `sources/source.tar` | Sources exactes du commit | Commit inscrit dans l'archive ; empreinte des entrées de construction |
| `documents/` | Ce dossier, les guides d'exploitation, les recettes, les ADR et `SECURITY.md`, que les guides font suivre | Empreintes du [manifeste d'évaluation](13-manifeste-evaluation.json) |
| `sbom/`, `crypto/` | SBOM et fournitures cryptographiques **de la version remise**. L'inventaire de la 0.17.20 ([19](19-inventaire-et-sbom.md)) et la fourniture de préparation ([04](04-mecanismes-cryptographiques.md)) sont dans `documents/` et n'en tiennent pas lieu | Présence seulement |
| `manifeste.json`, `BORDEREAU.md`, `SHA256SUMS` | Liste complète, bordereau de remise, empreintes | Recalculés à la vérification |

- **Une contradiction fait refuser le paquet ; une absence y est écrite.** Rien n'est déduit du seul identifiant Git.
- Le statut `candidate` est refusé tant qu'il manque une pièce ou que le manifeste d'évaluation ne désigne pas ce
  commit. Sinon, le paquet se dit « essai, pas un candidat ».
- Une version retirée (`tools/release/versions-retirees.json`) n'est ni assemblée, ni acceptée à la vérification, ni
  publiée par `publish-agents.mjs`.
- **Limite.** Le contrôle prouve que le paquet est entier et cohérent. Il ne prouve pas qui l'a produit : ni le
  certificat Sève ni les manifestes ne sont signés. L'empreinte de `SHA256SUMS` se transmet donc par un autre canal, en
  attendant le choix du § 11.
- **Constaté** le 24 décembre 2026 : essai de l'outil sur un poste, hors CI, avec les pièces publiées de la 0.17.20
  (sept canaux de release, trois images). Paquet assemblé et vérifié, statut « essai » ; manques écrits : commit absent de rmm-caddy, SBOM,
  fournitures cryptographiques, version non désignée comme candidate. Signatures non refaites, faute des outils.

## 11. Choix ouverts, à trancher par l'éditeur

**Les cinq choix sont ouverts au 25 décembre 2026.** Rien n'est décidé ici. Chaque choix retenu donnera lieu à un ADR.

| Choix | Options | Ce que chacune implique |
| --- | --- | --- |
| Objet évalué pour les images | A. image du registre ; B. archive de la release ; C. les deux, une seule construction | A : celle que l'exploitant installe par défaut. B : installation sans réseau, autre empreinte. C : changer `main.yml` et `images.yml` pour publier la même image |
| Format de provenance | A. empreinte de `SHA256SUMS` transmise par un autre canal (état actuel) ; B. paquet signé par une clé de l'éditeur ; C. attestation signée par la plateforme de construction (type SLSA) | A : rien à installer, repose sur une procédure. B : une clé de plus à garder. C : dépend d'un développement dans Sève |
| Séparation des clés | A. réglage actuel, prouvé par l'exploitant ; B. approbation humaine avant tout run qui signe ; C. signature sur un poste ou un service distinct de la construction | A : sans développement. B : une personne disponible à chaque version. C : chaîne de livraison à refaire |
| Vulnérabilités `HIGH` des images | A. informatif, avec délai et registre d'exceptions ; B. bloquant si un correctif existe ; C. bloquant toujours | A : discipline humaine. B : filtre absent de l'étape Sève, à développer. C : versions bloquées sans action possible |
| Signature macOS absente au tag | A. run vert, déclaré non signé (ADR 0017) ; B. run rouge, comme Windows | A : état actuel. B : des secrets absents bloquent la version macOS |
