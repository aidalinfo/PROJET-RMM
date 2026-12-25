# Suivi de la préparation et de l'évaluation

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-SUIVI-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Tableau de pilotage proposé ; affectations et décisions non approuvées |
| Base examinée | PROJET-RMM 0.9.0, commit `1bdb78cfc7ba27d708d3f8c014b803f89af57077` |
| Suivi principal | [Épopée #61](https://github.com/pulsemyit/Palmi/issues/61) ; [remise et évaluation #83](https://github.com/pulsemyit/Palmi/issues/83) |

## 1. État de départ et usage

Les documents éditeur sont rédigés comme projets, sans approbation du CESTI ou du CCN. Les constats
proviennent d'une revue statique ; les campagnes du [plan de tests](08-plan-evaluation-et-recette.md)
n'ont pas été exécutées pendant cette préparation. Le statut Sève déjà observé est décrit séparément
dans ce plan. Aucun laboratoire n'est sélectionné, aucun devis ou convention n'est acquis pour ce
dossier, aucune demande officielle n'est envoyée et aucun RTE ni certificat n'est produit.

À chaque revue de pilotage, actualiser les résultats et prochaines actions depuis les issues, sans
effacer les états précédents. Affecter les personnes, suppléants et moyens suivant le
[RACI administratif](12-dossier-administratif.md). Tous les pilotes ci-dessous sont des **rôles à
affecter**. Les dates et budgets seront décidés après cadrage et consultation ; aucun délai
d'obtention ni financement n'est présumé.

## 2. Étapes et conditions de passage

| Étape | Pilote proposé | État au 4 décembre 2026 | Condition de passage et suivi |
| --- | --- | --- | --- |
| 1 — Périmètre et recevabilité | Produit, sécurité, commanditaire | Profil Windows auto-hébergé proposé ; avis externes non obtenus | Confirmer parties, fonctions, variantes, référentiel et traitement IA auprès du CCN, avec le CESTI ; décision écrite [#62](https://github.com/pulsemyit/Palmi/issues/62), cible [#63](https://github.com/pulsemyit/Palmi/issues/63) |
| 2 — Options et automatisation | Architecture, mainteneurs console/serveur | Désactivation initiale proposée, non démontrée | Prouver la fermeture des routes, sessions et fonctions exclues [#65](https://github.com/pulsemyit/Palmi/issues/65). Si IA retenue : liaison au client OAuth [#66](https://github.com/pulsemyit/Palmi/issues/66) et approbation indépendante [#49](https://github.com/pulsemyit/Palmi/issues/49) |
| 3 — Contrôles bloquants | Sécurité, propriétaires des composants | Corrections et preuves restant à consolider | Contre-tests du transfert inter-organisations [#2](https://github.com/pulsemyit/Palmi/issues/2), authenticité des mises à jour [#39](https://github.com/pulsemyit/Palmi/issues/39), révocation [#67](https://github.com/pulsemyit/Palmi/issues/67), authentification privilégiée [#68](https://github.com/pulsemyit/Palmi/issues/68) |
| 4 — Dossier technique et exploitation | Sécurité, référent crypto, exploitation | Architecture, crypto et guides rédigés, non approuvés | Finaliser [#64](https://github.com/pulsemyit/Palmi/issues/64), rotations JWKS [#69](https://github.com/pulsemyit/Palmi/issues/69) et identités agent [#70](https://github.com/pulsemyit/Palmi/issues/70), guides [#71](https://github.com/pulsemyit/Palmi/issues/71)/[#72](https://github.com/pulsemyit/Palmi/issues/72), garanties documentaires [#76](https://github.com/pulsemyit/Palmi/issues/76) |
| 5 — Configuration et provenance | Livraison, mainteneurs | Chaîne relevée sur la 0.17.20, outil de paquet disponible ([10](10-configuration-et-livraison.md)) ; candidat non gelé | Preuves de l'exploitant de Sève et choix ouverts (10 § 9 et 11) [#75](https://github.com/pulsemyit/Palmi/issues/75), SBOM par cible [#74](https://github.com/pulsemyit/Palmi/issues/74) ; remplir le [manifeste](13-manifeste-evaluation.json) |
| 6 — Preuves et revalidation | Responsable tests, sécurité, exploitant tiers | Plan disponible ; nouveaux essais non exécutés | Produire preuves Sève/OS [#78](https://github.com/pulsemyit/Palmi/issues/78), revalider le backlog [#82](https://github.com/pulsemyit/Palmi/issues/82), faire jouer par un tiers le protocole d'installation, de restauration et de reprise [21](21-essai-installation-et-reprise.md) [#79](https://github.com/pulsemyit/Palmi/issues/79) |
| 7 — Devis, convention et demande | Direction, responsable démarche | Aucun engagement ni signature obtenu. Au 25 décembre 2026 : demande de devis prête, aucun laboratoire consulté ; décisions ADM-01 à ADM-12 ouvertes ([12](12-dossier-administratif.md) § 11) | Laboratoire compétent et indépendant retenu ; offre rattachée à une cible précise, reprise et coûts explicités, formulaire courant et signatures réelles [#81](https://github.com/pulsemyit/Palmi/issues/81) |
| 8 — Gel et remise | Produit, livraison, responsable démarche | Non réalisés | Versions approuvées, contrôles croisés du paquet, bordereau et accusé de réception par le canal convenu [#83](https://github.com/pulsemyit/Palmi/issues/83) |
| 9 — Évaluation indépendante | CESTI, interlocuteur éditeur | Non commencée dans cette démarche | Fournitures complémentaires et anomalies suivies ; changements convenus ; **RTE produit par le CESTI**, selon le [référentiel](01-referentiel-et-livrables.md) |
| 10 — Décision et suites | ANSSI/CCN ; commanditaire pour ses suites | Aucune décision | Conserver décision, portée, réserves et fournitures publiques ; appliquer la maintenance [#80](https://github.com/pulsemyit/Palmi/issues/80). Aucune communication de certification avant décision |

Les étapes se recouvrent : consulter tôt un laboratoire permet de cadrer son devis avant les dépenses
importantes. La numérotation indique les résultats à obtenir, pas un calendrier contractuel. Les
travaux de bornage [#73](https://github.com/pulsemyit/Palmi/issues/73) et de traces
[#77](https://github.com/pulsemyit/Palmi/issues/77) alimentent la campagne de preuves. Une priorité
P0/P1 est une priorité de préparation, selon le [registre des risques](05-menaces-et-risques.md),
sans équivalence automatique avec une gravité de vulnérabilité.

## 3. Registre des décisions ouvertes

| Décision | Choix à formaliser | Approbation recherchée / lien |
| --- | --- | --- |
| DEC-01 | Périmètre complet, OS, fonctions IA et services facultatifs ; exclusions techniquement démontrées | Produit et sécurité, puis cadrage CESTI/CCN ; #62/#63/#65 ; [cible](02-cible-de-securite.md), [flux](03-architecture-et-flux.md) |
| DEC-02 | Authenticité de publication, reprise autorisée, racines et renouvellement des clés | Produit, sécurité et livraison ; appréciation CESTI ; #39/#64/#69/#70 ; [cryptographie](04-mecanismes-cryptographiques.md) |
| DEC-03 | Niveau d'authentification, récupération, bornes de révocation et fermeture des canaux actifs | Sécurité et exploitation ; #67/#68 ; [administration](07-administration-utilisation.md) |
| DEC-04 | Configuration livrée, rôles SQL, réseau, installation indépendante et restauration des identités | Exploitation et livraison ; #71/#75/#79 ; [installation](06-installation-securisee.md) |
| DEC-05 | Support de la version évaluée, ressources, financement et contrat de laboratoire | Direction ; #80/#81 ; [maintenance](11-vulnerabilites-et-maintenance.md), [administratif](12-dossier-administratif.md) |

Pour chaque décision, enregistrer auteur habilité, date, alternatives, motivation, portée, conditions,
preuve et réexamen. Une acceptation interne du risque n'est pas un accord du CCN. Les propositions
restent marquées « ouvertes » jusqu'à réception d'une décision attribuée ; une réponse commerciale
et une décision de recevabilité sont conservées séparément.

## 4. Fiche de preuve et clôture d'une correction

Utiliser la fiche du [plan 08](08-plan-evaluation-et-recette.md) et reporter son identifiant dans la
[matrice](09-matrice-exigences-preuves.md) et le [registre d'issues](14-registre-issues.md).

| Champ obligatoire | Contenu à inscrire après l'essai |
| --- | --- |
| Identification | TEST-xx, issue, fonction FS-xx, menace T-xx, révision de la méthode |
| Configuration | SHA, empreintes/digests, OS et correctifs, options, banc et données fictives |
| Exécution | Exécutant/témoin, date, commande ou méthode, conditions initiales et quotas |
| Résultat | Attendu, observé, mesures ; réussi, échoué, bloqué ou non exécuté |
| Pièces | Rapports et traces expurgées, emplacement protégé, empreintes, référence Sève |
| Reprise | Commit correctif, relecture, nouveaux artefacts, contre-test, décision de clôture |

Un résultat ancien n'est réutilisable qu'avec une analyse de delta motivée. Un test présent dans le
code, un statut CI global ou un correctif source apparent ne clôt pas une anomalie. La clôture exige
la preuve pertinente sur la configuration concernée et une relecture identifiable ; toute réserve
reste visible. Les permissions locales, DPAPI, consentements et reprises exigent les OS représentatifs,
pas seulement une compilation croisée.

## 5. Questions du laboratoire et anomalies

Tenir un journal `CESTI-001`, `CESTI-002`, etc., distinct des références internes d'anomalies. Chaque
entrée comporte réception, auteur, question exacte, composant/version, fonction concernée, pilote,
réponse proposée, pièces, échéance **convenue**, décision du destinataire et état. Aucun échange ni
délai n'est prérempli comme ayant eu lieu.

États proposés : reçu, en analyse, réponse préparée, transmis, complément demandé, accepté/clôturé.
Une anomalie crée ou référence son ticket ; une question documentaire peut se résoudre par une
révision contrôlée. Un correctif entraîne une analyse d'impact, les essais nécessaires et une nouvelle
référence de livraison selon [10 — configuration](10-configuration-et-livraison.md). Ne jamais remplacer
silencieusement un fichier remis ; convenir des suites avec le laboratoire et le CCN selon la procédure.

## 6. Confidentialité, remise et communication

Séparer dossier public expurgé, preuves techniques à accès limité et secrets de test. Les vulnérabilités
non corrigées suivent [SECURITY.md](../../../SECURITY.md) et le [processus 11](11-vulnerabilites-et-maintenance.md) ;
le ticket public décrit objectif et critères sans procédure d'exploitation. Enregistrer destinataires,
droits d'accès, canal, empreintes et accusés de réception. Transmettre les secrets séparément, puis
révoquer les accès du banc lorsqu'ils ne sont plus nécessaires.

Avant remise, rapprocher chaque fichier du manifeste, de sa révision approuvée et de ses preuves.
Avant communication, distinguer préparation, évaluation en cours et certification effectivement
décidée, avec version et périmètre exacts. Le RTE et la décision ANSSI restent les productions de leurs
auteurs compétents ; ce suivi ne les remplace pas et ne garantit pas une issue favorable.
