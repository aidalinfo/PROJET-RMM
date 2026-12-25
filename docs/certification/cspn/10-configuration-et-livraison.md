# Gestion de configuration, construction et livraison

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-CM-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Processus proposé, avec état des mécanismes existants |
| Révision examinée | 1bdb78cfc7ba27d708d3f8c014b803f89af57077 |
| Pilote proposé | Responsable livraison, validation sécurité |

## 1. Identité de la configuration candidate

La version workspace et celle de la console sont 0.9.0. Les scripts de version assurent une cohérence des fichiers déclaratifs. Cette cohérence ne prouve ni le contenu des binaires ni la réussite de leurs essais.

Une configuration candidate doit être identifiée par un ensemble : commit, tag immuable retenu, variantes, options de compilation, images par digest, binaires par empreinte, migrations, configuration effective, dépendances et révision des guides. Le [manifeste](13-manifeste-evaluation.json) est prérempli avec les données de source ; les champs artefacts restent vides tant que la livraison n'existe pas.

La configuration effective part du modèle expurgé
[`deploy/compose/.env.cspn.example`](../../../deploy/compose/.env.cspn.example). Pour chaque livraison, consigner
l'empreinte de ce modèle et de `docker-compose.yml`, les empreintes des quatre images et le résultat des contrôles
du [guide d'installation § 7](06-installation-securisee.md). Le modèle engagé ne porte aucune empreinte d'image
réelle : elles viennent du manifeste de la livraison.

## 2. État de la chaîne actuelle

| Élément | Observé | Limite de preuve |
| --- | --- | --- |
| Verrous | Cargo.lock et pnpm-lock.yaml engagés | Certaines entrées peuvent ne pas être compilées sur une cible |
| Toolchain | rust-toolchain.toml et packageManager | Outils auxiliaires et paquets système du build inventoriés pour 0.17.20 ([document 19](19-inventaire-et-sbom.md)), à refaire au gel |
| Images | Plusieurs images de base épinglées par digest ; runtime nonroot pour serveur/console | Ne vaut pas provenance attestée de l'image finale |
| Gate | Sève, checks partagés, tests DB/C3, lints et audit dépendances non caché | Rapports exacts et empreintes de cache à conserver |
| Dépendances | cargo-audit et pnpm audit production high | Pas de veille quotidienne autonome démontrée ; #41 |
| Images vulnérables | Trivy présent | exit-code 0 dans les workflows observés : informatif, non bloquant |
| Signatures | Hooks Windows/Linux reportés ; macOS interne ; Android production contrôlée | Stratégies différentes ; ne pas annoncer un statut global « signé » |
| Publication | Manifests version/empreintes et contrôle SHA avant upload | Liaison origine, commit intégré et autorisation de signature à prouver |
| Secrets CI | Références à des secrets de livraison ; montages BuildKit | Permissions effectives de Sève non auditées ici, #50 reste à vérifier |
| Reproductibilité | Entrées partiellement figées | Reproductibilité bit à bit non démontrée |

Sources : .seve/workflows/checks.yml, main.yml, images.yml, agent-*.yml ; build/* ; tools/release/publish-agents.mjs ; docs/exploitation/ci.md.

## 3. Procédure de gel proposée

1. Choisir la branche et le SHA après résolution des issues retenues ; documenter les écarts acceptés.
2. Figer les systèmes et options du périmètre ; vérifier que les fonctions exclues sont réellement inactives.
3. Exécuter les contrôles Sève prévus par CLAUDE.md ; conserver les résultats complets, y compris les étapes réutilisées et les entrées qui justifient le cache.
4. Effectuer une nouvelle recherche de vulnérabilités au jour du gel ; aucun résultat ancien ne devient une veille actuelle par simple réemploi.
5. Construire depuis les sources approuvées, identifier le runner et les composants de build.
6. Signer les artefacts selon la politique approuvée et vérifier la signature avec un outil indépendant.
7. Produire le manifeste, les SBOM par cible et les rapports ; signer le paquet de remise.
8. Réinstaller depuis ce seul paquet sur le banc vierge, puis consigner les essais.
9. Faire valider le gel par le responsable produit et le responsable sécurité.
10. Transmettre au CESTI par le canal convenu ; ne pas remplacer un fichier remis sans gestion de version.

Ce processus est à mettre en œuvre. Aucun de ces passages n'est considéré réussi par la seule présence de ce document.

## 4. Authenticité des agents et des mises à jour

Le hook SIGN_COMMAND et le booléen signed d'un manifeste ne constituent pas, à eux seuls, une vérification cryptographique. Le contrôleur de mise à jour partagé par les agents Windows/Linux/macOS utilise actuellement une politique de signature désactivée. Une signature native de distribution macOS ne constitue pas une vérification par ce contrôleur. Le traitement doit couvrir la signature du contenu et des métadonnées sensibles : produit, version, architecture, taille, empreinte et politique de retour arrière.

Distinguer les clés privées TLS du serveur, les identités applicatives Ed25519 du serveur et des agents, les clés de signature de livraison et les clés de sauvegarde. Définir provisionnement de la racine de confiance, rotation, révocation, perte et compromission. Android contrôle le nom de package, le signataire et l'augmentation du versionCode ; cette branche doit conserver sa spécification distincte, y compris le parcours Play où la mise à jour depuis la console est désactivée.

L'étape de signature doit être réservée aux sources approuvées et à un contexte de livraison autorisé. Les protections réelles contre un tag arbitraire, un runner non fiable ou un cache partagé ne se déduisent pas du YAML seul. Les issues #10/#12/#39/#40/#50 pilotent ces vérifications.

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
| Sources / patchs | Archive du SHA final et comparaison avec baseline auditée |
| Artefacts | Binaires et images exacts, pas seulement URLs expirantes |
| Construction | Journal, runner, versions, permissions de signature et empreintes des entrées |
| Dépendances | SBOM par cible, résultats de veille datés, décisions d'exception |
| Tests | Rapports, commandes, paramètres expurgés, résultats et matériel du banc |
| Documentation | Révisions approuvées des guides et de la cible |
| Remise | Identité du destinataire, date, canal, empreintes et accusé de réception |

Les versions construites, leurs SBOM et les rapports de recherche d'avis restent dans la CI (choix de l'éditeur, [document 19](19-inventaire-et-sbom.md), § 8). Pour les autres pièces, la durée et le lieu de conservation seront approuvés en cohérence avec la maintenance et les engagements pris. Les preuves peuvent contenir des informations sensibles ; leur index public ne doit pas exposer secrets, données de clients ou détails d'une vulnérabilité non corrigée.

## 7. Changements et continuité

Chaque évolution ouvre une fiche d'impact : fichiers et composants changés, fonctions de sécurité, hypothèses, dépendances, interfaces, tests concernés, risques nouveaux et décision de réévaluation. Le CESTI/CCN est consulté selon la procédure applicable ; la version évaluée reste identifiable.

Le fonctionnement normal du produit peut continuer sur la branche principale. Seul le paquet approuvé constitue la référence de l'évaluation. Un correctif urgent doit être traité comme correctif de sécurité et analysé pour sa portée, sans attendre une démarche marketing.

## 8. Contrôle avant publication

Vérifier : aucune donnée secrète, identité/version exacte, origine des sources approuvées, signatures effectivement contrôlées, avis de sécurité traités, guides correspondants, rollback de récupération éprouvé, diffusion limitée aux artefacts autorisés. La communication décrit les fonctions et versions réellement couvertes ; aucun logo ni statut ANSSI anticipé.
