# 04 — Mécanismes cryptographiques et gestion des clés

**État : dossier de préparation, revue statique au 4 décembre 2026.**

La configuration étudiée est le commit `1bdb78cfc7ba27d708d3f8c014b803f89af57077`
(version déclarée `0.9.0`). Ce document décrit les mécanismes observés, leurs frontières de confiance
et les preuves à compléter. Il ne constitue ni une évaluation cryptographique, ni une attestation
de conformité ANSSI. Le périmètre et les plates-formes effectivement présentés au CESTI restent
à arrêter dans la cible de sécurité.

Les chemins et numéros de lignes cités correspondent à ce commit. Les documents officiels à employer
pour l'instruction sont recensés dans [01 — Référentiel et livrables](01-referentiel-et-livrables.md),
notamment le guide des mécanismes cryptographiques PG-083 version 3.00 du 20 mars 2026 et la procédure
CRY-P01 version 5.0 du 30 juin 2026. Leur applicabilité précise relève du cadrage avec le CESTI et l'ANSSI.

## 1. Propriétés réellement observées

| Sujet | Description de l'implémentation | Formulation à retenir dans le dossier |
|---|---|---|
| Canal agent–serveur | TLS 1.3, certificat serveur épinglé par SHA-256 ; aucune authentification TLS par certificat client | « TLS 1.3 avec épinglage serveur et authentification mutuelle applicative Ed25519 » ; éviter le terme « mTLS » |
| Identité d'un agent | Paire Ed25519 créée localement ; identifiant égal au SHA-256 de la clé publique | La clé privée n'est pas transmise par le protocole ; cela ne démontre pas qu'elle est matériellement non exportable |
| Identité serveur | Paire Ed25519 distincte de la clé privée TLS ; clé publique mémorisée à l'enrôlement | Deux matériels distincts sont nécessaires à la continuité de confiance : identité applicative et certificat/clé TLS |
| Relais terminal, fichiers et bureau | Deux connexions aboutissent au relais ; le serveur traite les trames | Confidentialité de transport selon chaque liaison ; aucune preuve de chiffrement applicatif de bout en bout entre navigateur et agent |
| Mises à jour Windows, Linux et macOS | TLS épinglé, taille et SHA-256 contrôlés ; politique de vérification de signature désactivée | Intégrité du contenu attendu par le serveur ; authenticité indépendante de l'éditeur non garantie par l'agent |
| Mises à jour Android, voie serveur | Vérification du nom du paquet, du signataire installé et d'un `versionCode` strictement supérieur avant installation système | Contrôles distincts de ceux des agents de bureau ; la voie Google Play utilise la distribution du magasin |

Sources : [TLS agent](../../../crates/agent/src/tls.rs), lignes 45–102 ;
[TLS serveur](../../../crates/server-gateway/src/identity.rs), lignes 159–167 ;
[protocole d'identité](../../../crates/protocol/src/handshake.rs), lignes 190–260 ;
[identifiant agent](../../../crates/protocol/src/ids.rs), lignes 10–22 ;
[relais agent](../../../crates/agent/src/relay.rs) ;
[politique de mise à jour](../../../crates/agent/src/update/mod.rs), lignes 74–96 et 307–315 ;
[mise à jour Android](../../../android/src/fr/pulsemyit/rmm/Updater.java), lignes 40–51 et 97–123.

Le serveur RMM demeure une autorité très privilégiée : il peut déjà ordonner des opérations sous
`root` ou `SYSTEM`. Une signature de mise à jour peut séparer l'autorité de publication des versions
de l'administration quotidienne ; elle ne remplace pas le contrôle des droits d'exécution de commandes.
Le modèle d'attaquant doit dire quelles compromissions du serveur, de l'hyperviseur, de l'administrateur
local et de la chaîne de construction sont considérées.

## 2. Inventaire des usages et primitives

| Identifiant | Usage | Primitives et paramètres observés | Source et point restant à documenter |
|---|---|---|---|
| CR-01 | Transport agent | TLS 1.3 uniquement ; fournisseur `rustls::crypto::ring::default_provider()` ; empreinte SHA-256 du certificat feuille DER | `agent/src/tls.rs:45–102`, `server-gateway/src/identity.rs:159–167`. Extraire les suites, groupes et schémas de signature effectivement activés pour chaque binaire de référence |
| CR-02 | Identités et défi de connexion | Ed25519 ; graine et clé publique de 32 octets, signature de 64 octets ; nonces de 32 octets ; transcription SHA-256 et séparation des rôles | `protocol/src/handshake.rs:20–30,190–260`, `agent/src/handshake.rs:103–154`. Analyse du protocole et résultats des essais négatifs à joindre |
| CR-03 | Génération d'identités et nonces | `getrandom::fill`, propagation de l'erreur si l'aléa échoue ; `Zeroizing` pour plusieurs graines temporaires | `agent/src/keystore.rs:52–56`, `server-gateway/src/identity.rs:178–197`, `agent/src/handshake.rs:103–104`. Cartographier l'API système effective par OS et les copies mémoire résiduelles |
| CR-04 | Jetons d'enrôlement | 32 octets aléatoires, encodage base64url et préfixe ; conservation du seul SHA-256 ; durée et nombre d'usages bornés ; consommation transactionnelle | `server-core/src/repo/enrollment.rs`. Maximum configuré : 30 jours et 10 000 usages ; fixer des valeurs d'exploitation adaptées au périmètre |
| CR-05 | Jetons d'ouverture de relais | 32 octets aléatoires, base64url ; empreinte SHA-256 ; comparaison en temps constant ; échéance et consommation dans le relais | `server-relay/src/token.rs:13–65`. Distinguer validité du jeton d'ouverture et durée de la session déjà ouverte |
| CR-06 | Empreintes de contenus | SHA-256 sur téléchargements, paquets et fichiers ; contrôles de taille associés | `agent/src/update/fetch.rs`, `agent/src/files/disk.rs`, `agent-windows/src/package/download.rs`. Une empreinte obtenue du même serveur que le contenu n'est pas une signature de l'éditeur |
| CR-07 | Protection locale Windows | DPAPI dans la portée utilisateur du compte de service `SYSTEM` ; ACL du répertoire d'état ; fichier de format versionné | `agent-windows/src/keystore.rs:1–10,73–124`, `agent-windows/src/acl.rs`. Collecter configuration et essais Windows réels ; ne pas assimiler DPAPI à un stockage matériel non exportable |
| CR-08 | Authentification API et MCP | JWT `EdDSA` uniquement côté vérificateur Rust, clé Ed25519 JWKS, `verify_strict`, contrôles d'émetteur, audience et temps ; séparation `typ: at+jwt` pour OAuth | `server-auth/src/verifier.rs` (`verified_payload`, `key`), `apps/console/server/lib/auth.ts` (plugin `jwt`). Rotation à 90 jours, recouvrement d'un jour, clés de 15 minutes au plus sans relecture (ADR 0040) |
| CR-09 | Mots de passe de pages publiques Android | NFKC, scrypt `N=16384`, `r=16`, `p=1`, sortie 64 octets ; sel de 16 octets aléatoires encodé en hexadécimal, la chaîne hexadécimale étant le sel passé à scrypt ; comparaison en temps constant | `server-core/src/password.rs:1–29,74–105`. Ce mécanisme Rust comporte une fixture de compatibilité Better Auth 1.7.28 ; ce n'est pas une revue complète de la bibliothèque d'authentification |
| CR-10 | Authentification humaine et second facteur | Better Auth 1.7.28 ; longueur minimale de mot de passe console de 12 caractères ; plugin `twoFactor` sans paramètres cryptographiques personnalisés dans l'appel examiné | `apps/console/package.json`, `apps/console/server/lib/auth.ts:476–481,564`. Documenter algorithmes et paramètres effectifs du hachage, du TOTP, des codes de secours et de la protection des secrets depuis le paquet verrouillé |
| CR-11 | Sauvegardes | Chiffrement par `age` vers destinataires ; SHA-256 des fichiers ; signature du manifeste avec `ssh-keygen -Y`, espace de noms `rmm-sauvegarde` | `deploy/backup/lib.sh:29–30,61–63,219–275`. Figer versions des outils, formats, types et tailles de clés réellement déployés ; chiffrement et authenticité sont deux contrôles distincts |
| CR-12 | Signature macOS | Certificat interne généré en RSA 3072, certificat signé SHA-256 ; signature Mach-O par `rcodesign` ; identité TCC liée au certificat ; pas d'horodatage ni de hardened runtime dans ce script | `tools/release/macos-signing-cert.sh:64–74`, `build/agent-macos/sign.sh:16–20,47–64`. Relever les algorithmes des signatures Mach-O produites, sans les déduire du seul certificat |
| CR-13 | Signature Android | APK signé et vérifié par les outils Android ; empreinte SHA-256 du certificat attendu contrôlée lorsqu'elle est configurée ; contrôle du signataire installé lors d'une mise à jour | `build/agent-android/package.sh:58–111`, `android/src/fr/pulsemyit/rmm/Updater.java:97–123`. Le type de clé de production doit provenir de la fiche du certificat public ; ne pas le déduire du générateur de clé de débogage |

### Dépendances figées dans le dépôt

Les versions suivantes sont présentes dans [Cargo.lock](../../../Cargo.lock) à la référence étudiée :
`rustls 0.23.46`, `ring 0.17.14`, `rcgen 0.13.2`, `ed25519-dalek 3.0.0`,
`getrandom 0.3.4` pour les dépendances directes concernées, `sha2 0.10.9`, `scrypt 0.11.0`
et `zeroize 1.9.2`. D'autres versions transitives de `getrandom` et `sha2` figurent aussi au verrou.
La console fixe `better-auth` et `@better-auth/oauth-provider` à `1.7.28` dans
[package.json](../../../apps/console/package.json).

Ces versions sont une base d'inventaire, pas une preuve d'absence de vulnérabilité ou d'approbation
cryptographique. Le dossier final doit joindre la résolution des dépendances et fonctionnalités
effectivement compilées, la nomenclature logicielle, les empreintes des binaires et images, les
versions des outils externes (`age`, OpenSSH, OpenSSL, `rcodesign`, outils Android), ainsi que la revue
de leurs avis de sécurité à la date du gel. Les suites TLS héritées d'un fournisseur par défaut
doivent être décrites à partir de cette résolution et vérifiées sur les binaires retenus.

## 3. Établissement de la confiance agent–serveur

L'installeur ou la configuration fournit une URL `wss://`, l'empreinte SHA-256 du certificat serveur
et, au premier enrôlement, un jeton de groupe. Leur acheminement initial constitue une hypothèse de
confiance à décrire : un épinglage n'authentifie pas l'origine du paquet d'installation qui l'a fourni.

Le client vérifie l'égalité de l'empreinte du certificat DER puis la signature de possession de clé
de la négociation TLS 1.3. Son vérificateur personnalisé ignore la chaîne de certification, le nom
du serveur, la date de validité et OCSP. Il ne s'agit pas d'une désactivation de toute vérification
TLS : la possession de la clé du certificat épinglé reste vérifiée. Ces choix et leurs conséquences
de renouvellement doivent apparaître dans la cible et le guide d'exploitation.

Au-dessus de TLS, les deux parties échangent des nonces de 32 octets. La transcription hachée réunit
le libellé `rmm-handshake-v1`, la version du protocole, l'empreinte du certificat, les deux nonces et
la clé publique de l'agent. L'agent et le serveur signent séparément un rôle, un octet nul et cette
transcription. `verify_strict` vérifie les signatures Ed25519. La clé publique d'identité serveur est
acquise lors du premier enrôlement sur le transport TLS déjà épinglé, puis toute clé différente est
refusée aux connexions suivantes. L'absence de clé connue au premier contact n'est donc pas une
confiance accordée à un serveur réseau quelconque.

Sources : [configuration agent](../../../crates/agent/src/config.rs) ;
[vérificateur TLS](../../../crates/agent/src/tls.rs), lignes 45–102 ;
[transcription](../../../crates/protocol/src/handshake.rs), lignes 190–260 ;
[contrôle de la clé serveur](../../../crates/agent/src/handshake.rs), lignes 115–157.

Les métadonnées `AgentInfo` et le jeton d'enrôlement sont transportés à l'intérieur de TLS ; ils ne
sont pas directement inclus dans la transcription applicative présentée ci-dessus. L'analyse de
protocole devra expliciter ce que couvre chacun des deux niveaux et examiner les transitions
d'enrôlement, reconnexion, révocation et reprise de session, sans attribuer aux seules signatures
applicatives la protection fournie par TLS.

## 4. Stockage et cycle de vie des secrets

| Matériel | Création et stockage observés | Limites et informations d'exploitation à compléter |
|---|---|---|
| Identité agent Unix/macOS | Graine Ed25519 brute dans `agent.key`, fichier privé et répertoire privé ; `server.pub` contient la clé publique serveur | `FileKeyStore` n'utilise ni TPM ni Secure Enclave. Les droits trop permissifs d'un fichier existant donnent lieu à un avertissement. Décrire administrateur de confiance, sauvegardes, clonage de machines et correction des droits |
| Identité agent Windows | Graine chiffrée par DPAPI utilisateur `SYSTEM`, fichier `agent.key.dpapi` ; ACL du répertoire d'état validée | Le processus de service doit déchiffrer la clé pour signer ; le mécanisme ne garantit pas la résistance à un attaquant déjà `SYSTEM`. Vérifier migration, restauration et comptes de service réels |
| Identité agent Android | `FileKeyStore` dans les données privées de l'application ; `allowBackup=false` dans le manifeste | Aucune intégration matérielle de type Android Keystore n'est démontrée par ce stockage. Décrire OS supportés, sauvegardes administrées, réenrôlement et destruction des données |
| Identité serveur | Graine Ed25519 de 32 octets dans `server-identity.key`, droits `0600`/répertoire `0700` à la création | Un matériel absent peut être généré au démarrage ; restaurer les fichiers attendus avant redémarrage. Définir propriétaires, sauvegarde séparée, rotation et réponse à compromission |
| Clé et certificat TLS du plan agent | PEM `agent-tls.key` et `agent-tls.crt`, ou fichiers fournis par configuration ; génération `rcgen` ; paire incomplète refusée | Le guide d'exploitation décrit la clé générée comme ECDSA P-256 ; joindre le certificat public extrait du binaire/déploiement retenu pour confirmer. Le certificat généré est annoncé valide jusqu'en 4096 et l'agent ne vérifie pas cette échéance |
| Jeton d'enrôlement | Secret généré côté serveur ; seul SHA-256 conservé en base ; validité/usages et révocation contrôlés atomiquement | Effacement du jeton de la configuration après enrôlement prévu dans l'agent ; vérifier les copies dans fichiers d'installation, QR codes et journaux sur toute la chaîne de distribution |
| Clés JWT/JWKS et secrets Better Auth | Gestion déléguée à Better Auth et au stockage console ; vérification par le serveur Rust | Protection au repos, rotation, suppression, restauration et borne en cas d'indisponibilité du JWKS décrites au § JWKS et dans le [guide d'exploitation](../../exploitation/cles-de-jetons.md) ; exercice sur la configuration candidate à joindre |
| Clés de sauvegarde et de signature de publication | Fournies par l'exploitant ou les secrets de construction selon la fonction | Identifier responsables, accès, procédures hors ligne, sauvegardes séparées, renouvellement et procédure de perte/compromission ; ne joindre que les données publiques au dossier diffusable |

Sources : [keystore commun](../../../crates/agent/src/keystore.rs), lignes 40–148 ;
[keystore Windows](../../../crates/agent-windows/src/keystore.rs), lignes 1–10 et 73–124 ;
[runtime Android](../../../crates/agent-android/src/runtime.rs), ligne 163 ;
[manifeste Android](../../../android/AndroidManifest.xml) ;
[identité serveur](../../../crates/server-gateway/src/identity.rs), lignes 90–127 et 178–229 ;
[matériel à sauvegarder](../../exploitation/serveur.md), lignes 172–193.

### Renouvellement et révocation : état et travail proposé

**Plan agent : état constaté le 23 décembre 2026 (version 0.17.20, issue
[#70](https://github.com/pulsemyit/Palmi/issues/70)).** Ce relevé décrit le comportement présent. La
politique décidée depuis pour les clés du serveur (renouvellement sur incident, soupçon ou changement
d'exploitant ; renouvellement complet en cas de compromission) figure dans l'ADR 0041 ; elle n'est ni outillée
ni éprouvée.

| Identité ou épingle | Détenteur et usage | Stockage et sauvegarde | Durée de vie | Changement et révocation constatés |
|---|---|---|---|---|
| Clé d'identité du serveur (Ed25519) | Serveur ; signe la poignée de main applicative | `server-identity.key` ; archive `materiel-crypto.tar.age`, chiffrée à part de la base | Aucune échéance | Remplaçable en changeant le fichier, serveur arrêté. Aucune révocation diffusée aux agents : ceux qui connaissent l'ancienne clé refusent la nouvelle |
| Clé et certificat TLS de l'écouteur agents | Serveur ; transport de tout le plan agent | `agent-tls.key`, `agent-tls.crt`, même archive ; un certificat fourni par l'exploitant est hors de cette sauvegarde | Certificat généré valable jusqu'en 4096 ; l'agent ne lit pas l'échéance | Tout nouveau certificat change l'empreinte, même avec les mêmes noms. Ni liste de révocation ni OCSP |
| Épingle TLS | Chaque agent ; seule racine de confiance du transport | `server_certificate_sha256` dans `agent.toml` ; pas de sauvegarde, valeur publique redonnée par `rmm-server cert-fingerprint` | Celle du certificat | Une seule épingle à la fois, lue au démarrage de l'agent. Se change sur le poste, par un administrateur |
| Clé du serveur enregistrée | Chaque agent ; continuité de l'identité du serveur | `server.pub`, dans le répertoire d'état | Sans échéance, depuis l'enrôlement | Jamais remplacée automatiquement. Effacée sur le poste, elle est réapprise du serveur dont le certificat est épinglé |
| Identité de l'agent (Ed25519) | Chaque agent ; authentifie la machine | Windows : `agent.key.dpapi` ; ailleurs : `agent.key`. Non sauvegardée par le produit | Aucune échéance | Côté serveur : désactivation (réversible) ou retrait de la machine. Renouvellement : état effacé, nouveau jeton, donc nouvelle machine |
| Jeton d'enrôlement | Administrateur puis installeur ; premier contact | SHA-256 en base ; en clair dans `agent.toml` jusqu'à l'enrôlement | 30 jours et 10 000 usages au plus | Révocation, échéance ou épuisement ; sans effet sur les agents déjà enrôlés |

Ce que montrent les tests ajoutés pour cette issue et ceux qui existaient :

| Situation | Comportement actuel | Test |
|---|---|---|
| Certificat remplacé, agent en marche | Refus pendant TLS, nouvelles tentatives sans fin ; retour seul si l'ancien certificat revient | [agent](../../../crates/agent/tests/renouvellement_identites.rs) |
| Épingle modifiée dans `agent.toml` | Sans effet jusqu'au redémarrage de l'agent ; ensuite, même identité, sans jeton, ancien certificat refusé | idem |
| Clé d'identité du serveur remplacée | Refus, y compris après redémarrage ; remise en confiance après effacement de `server.pub`, sans jeton ; ancienne clé ensuite refusée | idem |
| Agent hors ligne pendant tout le renouvellement | Refuse le nouveau matériel à son retour ; attend une intervention sur le poste | idem |
| Serveur démarré à vide, puis matériel restauré | Un autre matériel est créé et refusé ; le matériel sauvegardé ramène l'agent sur la même machine | [passerelle](../../../crates/server-gateway/tests/renouvellement_identites.rs) |
| Ancien matériel remis en service après un renouvellement | Refusé par les postes déjà remis en confiance, accepté par ceux qui ne l'ont pas été | idem |
| Identité d'agent renouvelée | Nouvelle machine ; l'ancienne identité vaut jusqu'au retrait de l'ancienne machine | idem |
| Désactivation pendant la poignée de main ([#17](https://github.com/pulsemyit/Palmi/issues/17)) | État relu après l'inscription de la session ; refus | [session.rs](../../../crates/server-gateway/src/session.rs) |
| Téléchargement par une machine désactivée ([#18](https://github.com/pulsemyit/Palmi/issues/18)) | Jeton refusé, pour les paquets et pour les mises à jour de l'agent | [paquets](../../../crates/server-tasks/tests/deploiements.rs), [mises à jour](../../../crates/server-core/tests/db_mises_a_jour.rs) |

Limites de ces preuves : agent Linux et `FileKeyStore`, matériel de test, un ou deux agents. Restent à
éprouver sur l'agent Windows x86_64 du profil proposé : DPAPI, droits du répertoire d'état, service,
réinstallation, durées. La restauration d'une base antérieure (machine désactivée ou enrôlée depuis)
n'est pas couverte ici ; [sauvegarde.md](../../exploitation/sauvegarde.md), § 5, en décrit les effets.
L'administrateur local du poste reste de confiance : il peut lire l'état de l'agent et changer ses
épingles.

**Transition authentifiée : conception acceptée, pas encore disponible dans le produit.** L'[ADR 0041](../../adr/0041-transition-authentifiee-des-identites-du-plan-agent.md)
décrit l'annonce du prochain couple certificat et clé, signée à la fois par le serveur et par une clé de secours
gardée hors ligne, la vie de cette clé, le poste absent, le vol des clés du serveur, l'analyse et les essais à
prévoir. Seuls les contenus signés et l'outil hors ligne sont écrits ; aucun agent ni serveur ne s'en sert.
Une PKI ou un HSM n'est pas une obligation automatique de la CSPN.

Pour les JWKS, la politique est fixée par
l'[ADR 0040](../../adr/0040-rotation-et-revocation-des-cles-de-jetons.md) :

| Situation | Délai maximal d'acceptation d'une clé retirée |
|---|---|
| révocation d'urgence (`SIGHUP`) | immédiat à la réception du signal ; accès fermé si la relecture échoue |
| retrait sans signal, JWKS lisible | 300 secondes (cycle du cache) |
| retrait sans signal, JWKS illisible | 900 secondes depuis la dernière lecture réussie (réglable de 300 à 3600) |

Les clés Ed25519 tournent tous les 90 jours et restent publiées un jour de plus. Elles sont chiffrées au
repos par Better Auth 1.7.28 (XChaCha20-Poly1305, clé dérivée de `BETTER_AUTH_SECRET` par SHA-256), qui
protège de même les secrets TOTP et les codes de secours. Procédures de révocation, de changement de secret
et de restauration : [clés de jetons](../../exploitation/cles-de-jetons.md). Les JWT durent 300 secondes
avec 10 secondes de tolérance ; le vérificateur refuse une durée plus longue et exige la date d'émission,
pour l'API comme pour le MCP. Une session du relais ouverte avec une clé révoquée se ferme donc au plus
320 secondes après le signal ; le redémarrage la coupe aussitôt. L'exercice du runbook sur la
configuration candidate reste à mener.

### Cas particulier du conteneur de clé macOS

Le script de génération du certificat interne emploie explicitement `PBE-SHA1-3DES` et un MAC SHA-1
pour le conteneur PKCS#12. Cet usage doit être inscrit à l'inventaire, soumis à la revue du CESTI et
remplacé par un format/paramétrage contemporain si la chaîne d'outils retenue le permet, ou faire
l'objet d'une justification documentée et limitée. L'empreinte SHA-1 utilisée comme identifiant
stable du certificat pour TCC est un usage distinct ; elle n'établit pas à elle seule l'algorithme de
signature des binaires. Source : [génération macOS](../../../tools/release/macos-signing-cert.sh),
lignes 64–83, et [signature macOS](../../../build/agent-macos/sign.sh), lignes 16–20 et 47–64.

## 5. Authenticité des mises à jour et reprise

| Plate-forme | Vérification applicative avant installation | Signature de distribution et décision à prendre |
|---|---|---|
| Windows | Taille et SHA-256 ; `SignaturePolicy::Disabled` | Signature Windows reportée dans les instructions du projet. Définir la politique de publication et de vérification, avec traitement des versions anciennes |
| Linux | Taille et SHA-256 ; `SignaturePolicy::Disabled` | Signature de publication reportée. Définir une racine d'authenticité adaptée à la distribution choisie |
| macOS | Taille et SHA-256 ; même vérification de mise à jour désactivée dans le cœur commun | Signature Mach-O interne possible si secrets présents ; construction non signée possible sinon. La présence d'une signature dans l'artefact ne démontre pas sa vérification par l'updater |
| Android serveur | Contrôle d'intégrité du téléchargement, même nom de paquet, mêmes signataires que l'application installée, `versionCode` croissant, installation par l'OS | Joindre certificat public de production et preuve de vérification APK. Étudier une rotation de signataire autorisée si elle fait partie de la politique ; la comparaison actuelle est stricte |
| Android Google Play | Auto-mise à jour par la console désactivée | Distinguer clé de chargement, clé de signature de l'application et dépendances au magasin dans le périmètre et les preuves |

Sources : [updater commun](../../../crates/agent/src/update/mod.rs), lignes 74–96, 307–315 et 568 ;
[updater Windows](../../../crates/agent-windows-host/src/update.rs), ligne 126 ;
[finalisation macOS](../../../build/agent-macos/finalize.sh), lignes 109–129 ;
[updater Android](../../../android/src/fr/pulsemyit/rmm/Updater.java), lignes 40–51 et 97–123 ;
[construction Android](../../../build/agent-android/package.sh), lignes 58–111.

Les rétrogradations Windows/Linux/macOS sont volontairement admises par
[ADR 0007](../../adr/0007-auto-mise-a-jour.md), ligne 88, comme moyen de reprise administrée. Le
dossier ne doit donc pas les présenter comme un oubli accidentel de comparaison sémantique. Si une
authenticité d'éditeur est retenue, il faut préciser la politique d'anti-rejeu et l'exception de reprise
autorisée : versions révoquées, manifeste lié au produit/OS/architecture/version/empreinte, expiration
éventuelle, rotation de la racine de publication et preuves d'échec fermé.

La correction est à coordonner avec [l'issue existante #39](https://github.com/pulsemyit/Palmi/issues/39),
qui traite la préparation de la signature, et avec les décisions de périmètre. Ni la signature TLS
ni une empreinte de téléchargement n'apportent à elles seules la signature d'un artefact de publication.

## 6. Frontières supplémentaires à expliciter

Le navigateur utilise le point d'entrée HTTPS de l'environnement de déploiement ; son certificat,
ses paramètres TLS et son renouvellement ne sont pas ceux de l'écouteur agent épinglé. Le chemin
du JWKS admet HTTP sur une adresse interne ou un nom de service sans point
([jwks.rs](../../../crates/server-auth/src/jwks.rs), lignes 50–88). Le caractère interne d'un nom
n'apporte pas de confidentialité ni d'authenticité cryptographique au transport : décrire le réseau
de confiance, ses administrateurs, l'isolation des services et, selon la cible, la protection de ce lien.

Le chiffrement des sauvegardes ne démontre pas le chiffrement des volumes en exploitation. De même,
la protection des clés d'identité n'englobe pas automatiquement mots de passe, secrets TOTP, sessions,
jetons OAuth, captures de bureau, sorties de terminal et pièces de diagnostic. Leur localisation et
leur cycle de vie doivent être reliés à l'inventaire des données sensibles et au modèle de menace.

## 7. Preuves à remettre et critères de préparation

Les preuves ci-dessous doivent porter sur une configuration identifiée, avec date, versions, résultat
observé et limites. Les journaux publics doivent être expurgés des secrets ; les pièces techniques
sensibles sont conservées dans l'espace prévu pour l'évaluation.

| Preuve | Contenu attendu | État au présent dossier |
|---|---|---|
| Fiche crypto exhaustive | Mécanisme, finalité, algorithme, taille, paramètres, bibliothèque, mode, source d'aléa, détenteur et durée de vie de chaque clé | Inventaire initial ci-dessus ; paramètres des dépendances et matériels déployés à compléter |
| Configuration TLS effective | Suites, groupes, schémas, certificats publics, séparation des écouteurs, refus des versions non admises, vérification de possession et de l'épinglage | Code lu ; négociation et certificats réels non collectés dans cette revue |
| Analyse du protocole applicatif | Transcription exacte, séparation des rôles, liaison TLS, bootstrap, rejet du rejeu et d'une mauvaise identité, états et erreurs | Construction décrite ; analyse spécialisée et résultats reproductibles à joindre |
| Conservation des clés par OS | Droits/ACL réels, compte de service, DPAPI, protection des sauvegardes, comportement après permissions altérées, clonage et corruption | Code lu ; essais sur Windows, Linux, macOS et Android de référence à produire |
| Rotation et réponse à compromission | Procédures et exercices pour identité serveur, agent, pin TLS, signature de publication, JWKS et sauvegardes | JWKS : politique, procédure et tests automatisés présents (ADR 0040), exercice à joindre. Autres clés : procédures partielles de sauvegarde ; politique et exercices de transition à compléter |
| Authenticité des mises à jour | Preuve de validation de la signature attendue ; refus d'une signature absente/fausse/révoquée, mauvais produit/OS/architecture, reprise autorisée | Android dispose de contrôles spécifiques ; politique désactivée dans l'updater des agents de bureau, suivi #39 |
| Enrôlement et révocation | Échéance, quota concurrent, retrait du jeton local, absence de secrets dans journaux, reconnexion d'une machine désactivée | Contrôles de base présents ; #17 et #18 corrigés et couverts par des tests automatisés (§ 4) ; recette Windows à produire |
| Traçabilité des versions et essais | Nomenclature, provenance des artefacts, empreintes, résultats Sève, couverture des propriétés annoncées et OS réels | Le verrou et les tests source existent ; ne pas les confondre avec une campagne de certification |

Des tests de nonces, rejeu, séparation des rôles et épinglage sont présents dans le protocole ; des
tests de téléchargement corrompu et de reprise figurent dans les modules de mise à jour. Ils n'ont
pas été exécutés localement lors de cette revue, conformément au mode Sève du projet. Un statut
`seve/gate` favorable associé au commit ne constitue pas, à lui seul, la preuve de chaque essai
cryptographique ou de chaque plate-forme : les rapports et journaux correspondant aux propriétés
revendiquées doivent être joints et vérifiés.

## 8. Décisions restant à prendre

1. Retenir les mécanismes et OS réellement inclus dans la cible, puis faire valider les frontières
   de confiance et les hypothèses d'administration par le CESTI.
2. Terminer l'inventaire des dépendances et paramètres effectifs, y compris les usages délégués à
   Better Auth, au système, à la terminaison HTTPS, à `age` et aux outils de signature.
3. Établir la politique des clés et des compromissions du plan agent ; relier séparément celle des
   clés JWT et celle des clés de publication.
4. Trancher l'authenticité des mises à jour dans la cible et compléter #39, sans annoncer comme
   implémentées les mesures reportées par le projet.
5. Produire les preuves sur les configurations gelées, puis soumettre au CESTI les mécanismes et
   choix qui nécessitent une appréciation cryptographique. Le choix d'une primitive connue ne suffit
   pas à conclure sur l'ensemble du protocole et de son exploitation.
