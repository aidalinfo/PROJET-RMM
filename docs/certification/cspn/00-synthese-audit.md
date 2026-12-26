# Synthèse de la revue préparatoire CSPN

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-REV-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| Source examinée | PROJET-RMM, version déclarée 0.9.0 |
| Commit de référence | 1bdb78cfc7ba27d708d3f8c014b803f89af57077 |
| Nature | Revue statique de préparation et analyse documentaire |
| Décision actuelle | Des travaux et preuves restent nécessaires avant remise comme candidat prêt à évaluer |
| Suivi | [Issue centrale #61](https://github.com/pulsemyit/Palmi/issues/61) et [registre](14-registre-issues.md) |

## 1. Conclusion et portée

Le dépôt possède déjà des mécanismes de sécurité structurants : séparation des organisations, droits vérifiés côté serveur, enrôlement contrôlé, chiffrement et identité du plan agent, audit, sauvegardes chiffrées et intégration continue. La préparation doit cependant traiter des frontières encore incomplètes et apporter des preuves sur une livraison précise. La seule présence de ces mécanismes ne permet pas de déclarer le produit certifiable ou résistant à une attaque d'un niveau déterminé.

Le dossier propose de commencer par une installation auto-hébergée comprenant console, serveur, configuration livrée et agents Windows x86_64. C'est une hypothèse de cadrage à discuter, pas une réduction déjà acceptée du produit. Les interfaces Linux, macOS, Android, OAuth et IA présentes côté serveur ne disparaissent pas du périmètre par une phrase dans la documentation. Leur inclusion ou leur désactivation complète doit être examinée.

Les fonctions d'IA exigent un échange d'éligibilité avec le CCN. Une décision de sécurité ne doit pas être confiée à une sortie d'IA ; la présence fonctionnelle de l'IA doit être déclarée et cadrée. Le [référentiel](01-referentiel-et-livrables.md) conserve les sources officielles et leurs limites d'accès. Aucun accord ANSSI ni choix de CESTI n'a été obtenu dans cette préparation.

## 2. Méthode et éléments examinés

La revue relie les frontières du code aux exigences du CDC et aux fournitures CSPN. Elle couvre notamment l'authentification Better Auth/JWT/JWKS, les rôles et organisations, les transferts de machines et déploiements, les sessions de relais, OAuth/MCP et les actions IA, le protocole agent, la cryptographie, les mises à jour, les assistants locaux, l'audit, Compose/Caddy, les sauvegardes et la chaîne Sève.

Les références principales sont consignées dans [03](03-architecture-et-flux.md) et [04](04-mecanismes-cryptographiques.md), puis dans les issues avec des liens vers le SHA étudié. Le registre historique a été lu pour éviter les doublons. Les constats y distinguent comportement source, correctif partiel, correction visible à éprouver et sujet non revalidé spécifiquement. Les labels de gravité existants ne sont pas recalculés.

Le code applicatif n'a pas été modifié dans cette préparation. Aucun test produit, test d'intrusion, test de charge ou scénario d'exploitation n'a été exécuté. Aucun matériel de production ni secret n'a été utilisé. Cette analyse ne prétend pas être une lecture exhaustive de chaque ligne, un audit de dépendances actualisé, une expertise de toutes les variantes OS ou une évaluation CESTI.

Le statut GitHub `seve/gate` du commit étudié était réussi le 4 décembre 2026 à 10:59:32 UTC. Le [lien de preuve Sève](https://seve.pulsemyit.fr/ui/proof?repo=projet-rmm&sha=1bdb78cfc7ba27d708d3f8c014b803f89af57077) a été repéré, sans acquisition de ses journaux détaillés. Il ne démontre pas l'exécution des nouveaux scénarios. Le [plan](08-plan-evaluation-et-recette.md) contient 46 cas dont les résultats restent à produire.

## 3. Protections existantes à conserver et à prouver

| Protection observée | Ce qu'elle apporte | Limite de la preuve actuelle |
| --- | --- | --- |
| OrgScope, capacités côté serveur, tests C3 | Organisation et droits explicites sur de nombreux chemins | Couverture exhaustive, transfert et asynchronisme à revalider |
| TLS 1.3 avec certificat serveur épinglé, puis défis Ed25519 | Confidentialité du transport et authentification applicative mutuelle | Ce n'est pas une authentification mutuelle par certificats TLS ; cycle de vie des clés à éprouver |
| Jetons d'enrôlement hachés, échéance/usages, consommation transactionnelle | Contrôle d'entrée des agents | Preuves de concurrence, révocation et reprise à conserver |
| TOTP disponible, limites de connexion et listes IP | Protections d'accès opérateur | MFA non imposée à tous les comptes ; fraîcheur de session distincte du facteur |
| SHA-256, taille, transport protégé, probation et rollback | Contrôles de transfert et de récupération d'une mise à jour | Signature éditeur non vérifiée par le contrôleur partagé des agents de bureau (constat du 4 décembre 2026). Depuis la 0.17.25, signature Ed25519 détachée vérifiée ; pas d'anti-retour de version (§ 2) |
| Événements transactionnels dans une partie du cœur | Cohérence de certaines mutations et de leur trace | Couverture inégale ; audit best effort ailleurs ; compte de base propriétaire |
| Sauvegardes age, manifeste signé et empreintes | Confidentialité et intégrité des fournitures de reprise | Fraîcheur, exception sans signature et recette externe à traiter |
| Verrous de dépendances, audits non cachés à la gate | Contrôle des dépendances lors de l'intégration | Veille entre commits, exceptions expirantes, SBOM des binaires et provenance à compléter |

## 4. Travaux prioritaires

### A. Cohérence entre organisation, machine et opération

Le transfert modifie le rattachement de la machine sans démontrer l'invalidation de toutes les cibles de déploiement antérieures. Le chemin de sélection examiné joint la machine par identifiant et peut conserver l'organisation de la cible historique. Ce constat justifie [#2](https://github.com/pulsemyit/Palmi/issues/2) et la recette de transfert de bout en bout ; il n'est pas présenté comme une exploitation exécutée.

Les grants de téléchargement requièrent aussi une politique explicite lors d'un transfert, d'une désactivation ou d'une suppression ([#18](https://github.com/pulsemyit/Palmi/issues/18)). Le contrôle C3 doit couvrir les ressources et les changements d'état, en plus des lectures ordinaires ([#19](https://github.com/pulsemyit/Palmi/issues/19)).

### B. Authenticité des mises à jour et provenance

Constat du 4 décembre 2026 : le contrôleur de mise à jour partagé par Windows, Linux et macOS utilisait une politique de signature désactivée. Les vérifications SHA-256, taille et TLS épinglé existent ; leur présence ne démontre pas une signature éditeur indépendante du serveur de distribution. Une signature native macOS maintient notamment une identité de distribution/TCC, mais ne remplace pas une vérification par ce contrôleur. Android suit un parcours différent avec vérification de package, de signataire et de progression de version.

Depuis la 0.17.25, ce contrôleur exige et vérifie avant le téléchargement une signature Ed25519 détachée, liée à la version, au système, à l'architecture, à la taille et au SHA-256 du binaire ([ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)). Limites : une version antérieure signée reste acceptée (pas d'anti-retour de version) et les autres limites de l'ADR demeurent. La mise à jour d'un vrai poste vers la 0.17.25 n'a pas encore été essayée, et la vérification ne s'exercera qu'à la mise à jour suivante. Cette mention ne revendique pas la propriété dans la cible et ne vaut pas preuve d'évaluation.

Le traitement doit donc prolonger [#39](https://github.com/pulsemyit/Palmi/issues/39), spécifier les racines et les reprises autorisées, et lier l'artefact à une source approuvée ([#75](https://github.com/pulsemyit/Palmi/issues/75)). La seule présence de noms de secrets dans les workflows ne prouve pas une fuite : les permissions et frontières de confiance de Sève restent à vérifier pour [#12](https://github.com/pulsemyit/Palmi/issues/12) et [#50](https://github.com/pulsemyit/Palmi/issues/50).

### C. Retrait de droits en cours d'utilisation

La courte durée d'un JWT limite le temps pendant lequel un jeton déjà émis peut autoriser de nouvelles requêtes, mais ne ferme pas automatiquement une session WebSocket déjà ouverte. Le code étudié ne fournit pas de borne générale démontrée entre le retrait d'un membre, rôle ou consentement et l'arrêt des accès déjà établis. [#67](https://github.com/pulsemyit/Palmi/issues/67) définit ce travail pour REST, OAuth, terminal, bureau et transferts.

La course entre décision d'authentification de l'agent et enregistrement de sa session ([#17](https://github.com/pulsemyit/Palmi/issues/17)), les téléchargements et le retrait de fonctionnalités ([#57](https://github.com/pulsemyit/Palmi/issues/57)) doivent suivre la même politique. Plusieurs fermetures de relais existent déjà et doivent être conservées.

### D. Authentification et accès automatisé

Le TOTP est disponible mais la politique de facteur privilégié et les parcours de récupération ne sont pas imposés de manière complète. La valeur de fraîcheur de session ne prouve pas à elle seule une authentification à deux facteurs. [#68](https://github.com/pulsemyit/Palmi/issues/68) demande de définir puis éprouver ce profil ; ce n'est pas l'affirmation d'une règle CSPN universelle indépendante du produit.

Pour l'IA, l'identifiant du client OAuth est enregistré dans les demandes, tandis que certains chemins de contrôle et de consommation se fondent sur l'utilisateur et l'organisation. [#66](https://github.com/pulsemyit/Palmi/issues/66) traite l'isolation entre deux clients autorisés représentant la même personne. Cela ne démontre pas un accès anonyme ou inter-organisations. L'indépendance du geste humain ([#49](https://github.com/pulsemyit/Palmi/issues/49)) reste à tester. L'exclusion proposée de l'IA exige de neutraliser toutes les interfaces correspondantes ([#65](https://github.com/pulsemyit/Palmi/issues/65)), car la fermeture du routeur MCP ne désactive pas à elle seule le fournisseur OAuth.

### E. Traçabilité, robustesse et frontières locales

Les sujets d'audit portent sur l'acteur réel en usurpation, les refus et échecs, les départs de spectateurs, certaines opérations de fichiers et les changements de paramètres. Un marqueur technique de troncature existe ; il ne remplace pas automatiquement l'événement d'audit attendu. [#77](https://github.com/pulsemyit/Palmi/issues/77) organise couverture, export et intégrité selon le modèle de confiance, en lien avec les tickets historiques.

Les budgets de connexion, les entrées agent, les enregistrements longs et les décodeurs doivent être mesurés dans [#73](https://github.com/pulsemyit/Palmi/issues/73). Les assistants de bureau et le stockage local exigent des recettes propres aux OS retenus. Les conditions de permissions, de noyau, de TCC et de KWin interdisent de généraliser une exploitabilité à partir d'une seule lecture source.

### F. Clés, exploitation et retour à un état connu

Le plan agent épingle le certificat et mémorise une identité serveur distincte. La procédure normale de renouvellement, la perte et la compromission sont à décrire et éprouver ([#70](https://github.com/pulsemyit/Palmi/issues/70)). Le cache JWKS a depuis reçu une borne d'âge des clés, une rotation et une procédure d'urgence ([ADR 0040](../../adr/0040-rotation-et-revocation-des-cles-de-jetons.md), [#69](https://github.com/pulsemyit/Palmi/issues/69)) ; l'exercice de cette procédure sur la configuration candidate reste à mener.

La restauration doit rétablir l'identité applicative serveur et le matériel TLS avant le premier démarrage, avec contrôle d'ancienneté et des droits restaurés. Le durcissement Compose, le rôle SQL partagé, les contextes de construction et les secrets nécessitent des décisions et des essais précis. [#79](https://github.com/pulsemyit/Palmi/issues/79) exige une installation puis une reprise depuis les seuls guides et fournitures par un relecteur extérieur.

## 5. Corrections déjà visibles et dette documentaire

| Issue | Relecture au commit étudié | Suite attendue |
| --- | --- | --- |
| [#20](https://github.com/pulsemyit/Palmi/issues/20) | Masquage des invitations et de plusieurs en-têtes présent | Recette proxy et extension aux nouveaux liens à capacité |
| [#21](https://github.com/pulsemyit/Palmi/issues/21) | Garde owner par identifiant/adresse et tests ciblés présents | Résultats Sève de la livraison |
| [#30](https://github.com/pulsemyit/Palmi/issues/30) | Purge des audits réellement appelée par le planificateur | Preuve de périodicité et de frontière de rétention |
| [#33](https://github.com/pulsemyit/Palmi/issues/33) | Guide désormais explicite sur l'IP Caddy du plan agent | Cohérence de toutes les promesses et recette de traçabilité |

Ces observations ne ferment aucun ticket. Elles évitent de compter un signalement ancien comme un nouveau défaut inchangé. Le [registre](14-registre-issues.md) conserve aussi les améliorations partielles des autres sujets.

Le CDC utilise encore des formulations trop fortes ou ambiguës : chiffrement de bout en bout, TLS mutuel, identité non transférable, audit non répudiable et signature des mises à jour. [#76](https://github.com/pulsemyit/Palmi/issues/76) demande de les rapprocher des propriétés démontrées. Les clés locales protégées par fichier ou DPAPI ne constituent pas une preuve d'identité matériellement non exportable ; le serveur et le relais accèdent aux données après terminaison de leurs canaux.

## 6. Livrables, clôture et passage au CESTI

Le [sommaire](README.md) donne les 16 documents numérotés et leurs statuts. Le [manifeste](13-manifeste-evaluation.json) conserve des empreintes de sources et documents, sans inventer des images ni des binaires. Les 23 nouvelles issues organisent le cadrage, les écarts supplémentaires et la production des preuves. Des compléments datés ont été publiés dans 45 issues existantes : ils conservent le signalement original et ajoutent état de relecture, références et critères de clôture. Les 13 autres issues préexistantes sont inventoriées sans approfondissement spécifique dans cette revue.

Les portes de sortie sont successives : périmètre recevable et propriétés choisies ; corrections et guides cohérents ; livraison identifiée ; résultats Sève et recettes OS ; examen du passif ; paquet contrôlé remis au CESTI. Le laboratoire prépare son RTE et l'ANSSI prend sa propre décision. Ni le rapport indépendant ni un certificat ne peuvent être pré-rédigés par l'éditeur comme des résultats acquis.

Les coûts, durées et pièces administratives restent à arrêter avec les parties identifiées. Le document [12](12-dossier-administratif.md) prépare la consultation et les questions de financement sans annoncer de prise en charge obtenue. La feuille de route [15](15-suivi-evaluation.md) permet d'affecter les responsables et de suivre les décisions sans créer de calendrier fictif.
