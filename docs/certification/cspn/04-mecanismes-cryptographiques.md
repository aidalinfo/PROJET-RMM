# 04 — Mécanismes cryptographiques et gestion des clés

**État : fourniture de préparation, relue le 25 décembre 2026. Ni évaluation cryptographique, ni
attestation de conformité ANSSI ; relecture par une personne compétente à faire.**

| Référence | Valeur |
|---|---|
| Code relu | `main`, commit `3daac417`, postérieur à la version 0.17.24 ; chemins et lignes cités à ce commit |
| Binaires examinés | Release `v0.17.20`, commit `ff711e80` : agent Windows x86_64, images serveur, console et Caddy, relevés le 24 décembre 2026 (§ 9). **Les binaires de la 0.17.24 n'ont pas été relevés** ; écarts au § 1.1 |
| Essais | Run Sève `r_p4q8yfhc67r1e50h` (§ 8) |
| Périmètre | Console, serveur, Caddy, PostgreSQL et agent Windows x86_64, en auto-hébergement seul ([16](16-perimetre-et-applicabilite.md)). Le profil `RMM_PROFILE=cspn` n'est pas développé : rien ici ne le décrit comme livré |
| Hors périmètre | Agents Linux, macOS, Android et Windows aarch64 : § 10, pour mémoire |

Trois niveaux de preuve sont distingués : **lu** (code source ou paquet verrouillé), **constaté** (relevé
sur un binaire ou une image livrés), **essayé** (test joué dans le run cité). Les référentiels à employer,
PG-083 version 3.00 du 20 mars 2026 et CRY-P-01 version 5.0 du 30 juin 2026, sont recensés dans
[01](01-referentiel-et-livrables.md) ; ce document n'affirme de conformité à aucun des deux.

## 1. Propriétés observées et formulations à retenir

| Sujet | Ce que fait l'implémentation | Formulation à retenir |
|---|---|---|
| Canal agent–serveur | TLS 1.3 seul ; certificat serveur épinglé par SHA-256 ; aucun certificat client | « TLS 1.3 avec épinglage du serveur et authentification mutuelle applicative Ed25519 » ; **pas de mTLS** |
| Identité d'un agent | Paire Ed25519 créée sur le poste ; identifiant = SHA-256 de la clé publique | La clé privée n'est pas transmise par le protocole ; elle n'est pas « non exportable » |
| Identité du serveur | Paire Ed25519 distincte de la clé TLS ; clé publique enregistrée par l'agent à l'enrôlement | La continuité de confiance dépend de deux matériels distincts |
| Terminal, fichiers, bureau | Deux liaisons aboutissent au relais ; le serveur traite les trames | Confidentialité par liaison ; **le serveur voit le contenu, pas de chiffrement de bout en bout** |
| Mise à jour de l'agent Windows | TLS épinglé, taille et SHA-256 ; depuis la 0.17.25, postérieure au commit relu, signature Ed25519 détachée ([ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)) | L'agent vérifie que la version est signée par une clé publique qu'il contient |
| Signature de l'agent Windows | Authenticode posé et vérifié à la construction (ADR 0032) | Signature contrôlable par Windows et l'administrateur, **pas par l'agent** |

Le serveur RMM est une autorité très privilégiée : il peut déjà ordonner des opérations sous `SYSTEM`. Le
modèle d'attaquant doit dire quelles compromissions (serveur, hyperviseur, administrateur local, chaîne de
construction) sont considérées.

### 1.1 Ce qui a changé depuis la 0.17.20

Les relevés sur binaires de ce document (« constaté ») valent pour la 0.17.20 seulement. Comparaison des sources
de `ff711e80` avec la version 0.17.24, puis avec le commit relu :

| Élément | De 0.17.20 à 0.17.24 | De 0.17.24 au commit relu, dans aucune version publiée |
|---|---|---|
| Bibliothèques tierces (`Cargo.lock`, `pnpm-lock.yaml`), Caddy, version de Rust | Aucun changement | Aucun changement ; une crate interne ajoutée, `rmm-recovery` |
| Clés de jetons et cache JWKS | Rotation, durée des jetons plafonnée, âge du cache borné, révocation par signal ([#69](https://github.com/pulsemyit/Palmi/issues/69), § 11) | — |
| Identités du plan agent | Aucun changement | Contenus signés et outil hors ligne d'une future transition, sans effet sur l'agent ni sur le serveur ([#70](https://github.com/pulsemyit/Palmi/issues/70), § 11) |
| TLS, poignée de main, stockage des clés de l'agent | Aucun changement du code de production | Fonctions de signature partagées avec la transition ; message signé identique |
| Signature de l'agent Windows | Étape de construction séparée, qui ne reçoit que les binaires à signer (#291, [ADR 0032](../../adr/0032-signature-agent-windows-azure-artifact-signing.md)) ; service et vérification inchangés | — |
| Sauvegardes | Restauration en deux temps et droits réduits ; chiffrement et signature inchangés | — |

Une version des bibliothèques inchangée ne remplace pas un relevé : il sera refait sur la version gelée (§ 13).

## 2. Inventaire des usages dans le périmètre

Notations : tailles en octets sauf mention contraire. « Fermé » : l'opération est refusée, sans repli.

| Id | Usage | Primitive, tailles, encodage | Aléa et nonce | Fournisseur | En erreur | Source |
|---|---|---|---|---|---|---|
| CR-01 | Transport agent | TLS 1.3 (§ 3) ; épingle = SHA-256 du certificat feuille DER | Clés éphémères et aléas TLS par `ring::rand::SystemRandom` | rustls 0.23.46, ring 0.17.14 | Fermé avant tout envoi applicatif | [tls.rs](../../../crates/agent/src/tls.rs) 29–103, [identity.rs](../../../crates/server-gateway/src/identity.rs) 161–168 |
| CR-02 | Authentification applicative | Ed25519 : graine 32, clé publique 32, signature 64 ; transcription SHA-256 ; messages JSON versionnés | Un nonce de 32 par partie et par connexion | ed25519-dalek 3.0.0, sha2 | Fermé : version, nonce, signature ou identité inattendus | [handshake.rs](../../../crates/protocol/src/handshake.rs) 200–303 |
| CR-03 | Création des identités Ed25519 | Graine de 32 tirée directement de l'aléa système | `getrandom::fill` | getrandom 0.3.4 | Erreur, aucune clé écrite | [keystore.rs](../../../crates/agent/src/keystore.rs) 41–57, [identity.rs](../../../crates/server-gateway/src/identity.rs) 178–204 |
| CR-04 | Jeton d'enrôlement | 32, base64url sans remplissage, préfixe ; seul le SHA-256 est conservé | `getrandom::fill` | getrandom, sha2 | Création refusée sans aléa ; jeton expiré, révoqué ou épuisé refusé | [enrollment.rs](../../../crates/server-core/src/repo/enrollment.rs) 104–114 |
| CR-05 | Jeton d'ouverture de relais | 32, base64url ; SHA-256 conservé ; comparaison en temps constant ; échéance et usage unique | `getrandom::fill` | sha2, subtle | `RandomUnavailable`, relais non ouvert | [token.rs](../../../crates/server-relay/src/token.rs) 50–75 |
| CR-06 | Empreintes de contenus | SHA-256 et taille : mises à jour, paquets, fichiers | Sans objet | sha2 | Fichier refusé | [fetch.rs](../../../crates/agent/src/update/fetch.rs) 141 |
| CR-07 | Protection de la clé agent | DPAPI, portée du compte de service (`SYSTEM`), sans interface ; en-tête `RMMK` et version 1 ; DACL du répertoire | Interne à DPAPI ; l'« entropie » passée est une constante publique : séparation de contexte, pas un secret | Windows, `crypt32.dll` | Fermé : `Corrupt` ou `Protection`, pas de régénération | [keystore.rs](../../../crates/agent-windows/src/keystore.rs) 38–102 et 216–315, [acl.rs](../../../crates/agent-windows/src/acl.rs) |
| CR-08 | Jetons d'API et du serveur MCP | JWT EdDSA (Ed25519), clé choisie par `kid` dans le JWKS ; 300 s au plus de `iat` à `exp`, tolérance 10 s ; clés renouvelées tous les 90 jours (§ 11) | Émission par la console (CR-18) | Émission jose 6.2.18 ; vérification ed25519-dalek, `verify_strict` | Refus de tout autre algorithme, de `crit`, d'un `kid` absent ou inconnu, d'une durée plus longue, d'un `iat` absent ou futur ; clés trop anciennes : accès fermé | [verifier.rs](../../../crates/server-auth/src/verifier.rs) 27–37, 245–300 et 319–360, [claims.rs](../../../crates/server-auth/src/claims.rs) |
| CR-10 | Mots de passe de la console | § 5 | § 5 | Better Auth, `node:crypto` | § 5 | Paquet livré |
| CR-11 | Sauvegardes | Chiffrement `age` vers clés publiques ; SHA-256 par fichier ; manifeste signé `ssh-keygen -Y`, espace de noms `rmm-sauvegarde` | Outils de l'hôte | `age`, OpenSSH, OpenSSL de l'hôte, non figés | Restauration refusée si empreinte ou signature fausse | [lib.sh](../../../deploy/backup/lib.sh) 27–30, 61–67, 204–275 |
| CR-14 | Certificat de l'écouteur agents | ECDSA P-256, signature SHA-256, auto-signé ; PEM, clé PKCS#8 ; ou paire fournie par l'exploitant | ring | rcgen 0.13.2, ring | Paire incomplète refusée | [identity.rs](../../../crates/server-gateway/src/identity.rs) 206–230 |
| CR-15 | Second facteur, codes de secours | § 5 | § 5 | Better Auth | § 5 | Paquet livré |
| CR-16 | Secrets chiffrés en base par la console | § 5 | § 5 | Better Auth, @noble/ciphers | § 5 | Paquet livré |
| CR-17 | Cookies, lien d'invitation | HMAC-SHA-256 | Sans objet | Better Auth ; `node:crypto` | Signature fausse refusée | [invitation-key.ts](../../../apps/console/server/lib/invitation-key.ts) 6–17 |
| CR-18 | Clés JWKS | § 5 | § 5 | Better Auth, jose | § 5 | Paquet livré |
| CR-19 | HTTPS de la console | § 6 | Go `crypto/rand` | Caddy 2.11.9, Go 1.27.5 | § 6 | [Caddyfile](../../../deploy/compose/caddy/Caddyfile) |
| CR-20 | Secrets de déploiement | 32 en hexadécimal, fichier `0600` | `openssl rand` de l'hôte | OpenSSL de l'hôte, non figé | Script arrêté | [generate-secrets.sh](../../../deploy/compose/generate-secrets.sh) 13–40 |
| CR-21 | Signature de l'agent Windows | § 7 | Service de signature | Azure Artifact Signing, jsign 7.6 | Construction rouge au tag `v*` | [sign.sh](../../../build/agent-windows/sign.sh), [verify.sh](../../../build/agent-windows/verify.sh) |

Les identifiants CR-01 à CR-13 gardent le sens de la révision précédente ; CR-14 et suivants sont nouveaux.
Hors périmètre : CR-09, mot de passe des pages de téléchargement Android (scrypt, mêmes paramètres qu'au § 5,
[password.rs](../../../crates/server-core/src/password.rs)), à ne pas confondre avec l'authentification de la
console ; CR-12 et CR-13, signatures macOS et Android (§ 10).

### 2.1 Source d'aléa réellement appelée

| Composant | Appel applicatif | API système | Preuve | En échec |
|---|---|---|---|---|
| Agent Windows : graine Ed25519, nonces | `getrandom` 0.3.4 | `ProcessPrng` (`bcryptprimitives.dll`) | Import constaté dans l'exe ; attribution lue dans la source du crate | Le crate traite cette API comme infaillible : pas de chemin d'erreur à observer |
| Agent Windows : TLS | ring → `getrandom` 0.2.17 | `BCryptGenRandom` (`bcrypt.dll`) | Import constaté ; attribution lue | ring renvoie une erreur, la connexion échoue |
| Serveur (Linux) | `getrandom` 0.3.4 et ring | `getrandom(2)` ; repli sur `/dev/urandom` si l'appel est absent ou interdit | Import constaté dans l'ELF ; repli lu | Clé non créée, connexion refusée |
| Console | `node:crypto` et WebCrypto | OpenSSL 3.5.10 intégré à Node 24.24.0 | Versions constatées dans l'image | Exception |
| Caddy | Go `crypto/rand` | Non relevée | — | Non relevé |

Une panne réelle de `getrandom(2)` est provoquée sous Linux sur le cœur commun de l'agent (§ 8). Elle ne
prouve rien du comportement de Windows. Aucun générateur non cryptographique n'intervient dans une clé, un
nonce ou un jeton ; le nom des fichiers temporaires de l'agent Windows vient d'un hachage aléatoire
ordinaire, l'exclusivité étant assurée par la création exclusive du fichier.

## 3. TLS du plan agent : paramètres proposés et négociés

Relevé par essai sur la configuration du produit, et non déduit du verrou de dépendances :

| Paramètre | Proposé par l'agent (`ClientHello` réel) | Négocié entre l'agent et la passerelle |
|---|---|---|
| Version | TLS 1.3 seul | TLS 1.3 |
| Suites | `AES_256_GCM_SHA384`, `AES_128_GCM_SHA256`, `CHACHA20_POLY1305_SHA256` | `AES_256_GCM_SHA384` |
| Groupes | X25519, secp256r1, secp384r1 | X25519 |
| Schémas de signature | ECDSA P-256/SHA-256 et P-384/SHA-384 ; Ed25519 ; RSA-PSS et RSA PKCS#1 v1.5 en SHA-256/384/512 | ECDSA P-256/SHA-256 (certificat généré) |
| ALPN | Aucun | Aucun |
| Certificat client | — | Aucun demandé |
| Reprise de session | Possible dans un même processus | Observée, avec un nouvel échange éphémère |

- **TLS 1.3 n'emploie pas** les schémas RSA PKCS#1 v1.5 pour signer la négociation ; ils sont annoncés parce
  qu'ils figurent dans la liste du fournisseur.
- **Fonctionnalités compilées.** L'exe Windows x86_64 livré ne contient aucune des étiquettes du code
  TLS 1.2 de rustls et contient celles de TLS 1.3 : TLS 1.2 n'y est pas compilé. Le binaire serveur contient
  les deux, à cause de son client HTTP ; son écouteur agents reste limité à TLS 1.3 par configuration, et un
  client limité à TLS 1.2 est refusé (essai).
- **Épinglage.** Le vérificateur compare l'empreinte du certificat puis vérifie la signature de possession de
  la clé. Il ignore volontairement la chaîne, le nom, la date et OCSP : la révocation et l'échéance n'ont donc
  aucun effet sur l'agent. Le certificat généré est valide jusqu'en 4096.
- **Certificat fourni.** Un exploitant peut fournir sa paire : la signature négociée dépend alors de sa clé.
- **Reprise et 0-RTT.** Le serveur garde les sessions en mémoire (256 entrées) ; 0-RTT n'est pas activé.
  L'authentification applicative du § 4 est refaite à chaque connexion, reprise ou non.
- **Limite de l'essai.** La négociation est jouée sous Linux avec le code du produit. Elle n'a pas été
  capturée depuis l'exe Windows livré.

## 4. Composition TLS épinglé et authentification Ed25519

**Amorçage.** L'installeur ou la configuration apporte l'URL `wss://`, l'empreinte du certificat et un jeton
de groupe. Leur acheminement est une hypothèse de confiance : l'épinglage n'authentifie pas l'origine du
paquet qui l'a fourni.

**Échange** ([protocole](../../../crates/protocol/src/handshake.rs) 200–303,
[agent](../../../crates/agent/src/handshake.rs) 99–165,
[passerelle](../../../crates/server-gateway/src/handshake.rs) 126–227) :

1. l'agent ouvre TLS, contrôle l'épingle, puis envoie sa version et son nonce ;
2. le serveur refuse une version différente, sinon répond par son nonce et l'empreinte de son certificat ;
3. l'agent contrôle version et empreinte, puis envoie clé publique, signature, métadonnées et, au premier
   contact, le jeton ;
4. le serveur vérifie la signature avant d'admettre l'agent, puis signe à son tour ; l'agent vérifie.

Transcription : SHA-256 de `rmm-handshake-v1` ‖ version (16 bits, gros-boutiste) ‖ SHA-256 du certificat ‖
nonce agent ‖ nonce serveur ‖ clé publique agent. Chaque partie signe son rôle, un octet nul, puis ce haché.
La vérification est `verify_strict`.

| Élément | Couvert par la signature applicative | Couvert par TLS |
|---|---|---|
| Version, empreinte du certificat, nonces, clé publique agent, rôle | Oui | Oui |
| Métadonnées de l'agent, jeton d'enrôlement, clé publique du serveur | **Non** | Oui |
| Trames de la session établie | **Non** | Oui |

**Premier contact.** L'agent n'a pas encore de clé de serveur : il accepte celle présentée sur le canal déjà
épinglé, vérifie sa signature et l'enregistre. Toute autre clé est ensuite refusée. La confiance initiale
repose donc sur l'épingle.

**Lien entre les deux niveaux.** La transcription lie l'empreinte du certificat, pas un secret exporté de la
session TLS. L'appréciation de ce choix est une question posée au CESTI (§ 12).

**Frontières de déchiffrement.**

| Liaison | Chiffrement | Qui voit le contenu |
|---|---|---|
| Agent ↔ `rmm-server` | TLS 1.3 épinglé, de bout en bout entre ces deux points ; Caddy aiguille sur le nom SNI sans déchiffrer | `rmm-server` |
| Navigateur ↔ Caddy | HTTPS | Caddy, puis les services |
| Caddy ↔ console et `rmm-server` | **HTTP en clair**, réseau Compose | Hôte et réseau interne |
| Services ↔ PostgreSQL | **Sans TLS**, réseau Compose | Hôte et réseau interne |
| `rmm-server` → JWKS de la console | **HTTP en clair**, réseau Compose | Hôte et réseau interne |

Le caractère interne d'un nom n'apporte ni confidentialité ni authenticité : l'isolation du réseau Compose et
la confiance dans l'administrateur de l'hôte sont des hypothèses de la cible.

## 5. Better Auth 1.7.28, lu dans l'image livrée

Le code lu est celui de l'image console de la release (better-auth et @better-auth/core 1.7.28,
@better-auth/utils 0.5.1, @noble/ciphers 2.4.0, jose 6.2.18), avec les options de
[auth.ts](../../../apps/console/server/lib/auth.ts) (66–74, 1020–1023, 1180–1187). Rien n'est extrapolé de la
fixture Rust.

| Usage | Mécanisme et paramètres | Aléa | Stockage | En erreur |
|---|---|---|---|---|
| Mot de passe (12 caractères au moins) | NFKC, scrypt N=16384, r=16, p=1, sortie 64 ; format `sel:clé` hexadécimal | Sel de 16 ; sa forme hexadécimale est la valeur passée à scrypt | Haché | Haché mal formé : erreur |
| TOTP | HMAC-SHA-1, 6 chiffres, 30 s, fenêtre de ±1 pas | Secret de 32 caractères sur un alphabet de 64 (192 bits) | Chiffré (ligne « Chiffrement ») | 5 essais par défi ; compte verrouillé 900 s après 10 échecs |
| Codes de secours | 10 codes de 10 caractères alphanumériques (environ 59 bits), usage unique | `crypto.getRandomValues`, sans biais de modulo | Chiffrés, non hachés | Code inconnu refusé |
| Chiffrement des secrets | XChaCha20-Poly1305 ; clé = SHA-256 de `BETTER_AUTH_SECRET` ; hexadécimal | Nonce de 24 tiré à chaque chiffrement, placé en tête | — | Authentification fausse : exception |
| Clés JWKS | Ed25519, JWT `EdDSA` ; `kid` = identifiant de ligne | jose / WebCrypto | Clé privée chiffrée par la ligne précédente ; clé publique en clair | Secret changé : erreur, pas de régénération silencieuse |
| Session, appareil de confiance | Jeton de session de 32 caractères ; cookies signés HMAC-SHA-256 ; appareil de confiance 30 jours, révocable | `crypto.getRandomValues` | Base de la console | Signature fausse refusée |

- `BETTER_AUTH_SECRET` protège à la fois cookies, invitations, secrets TOTP, codes de secours et clés JWKS. La
  console refuse de démarrer sous 32 caractères ([config.ts](../../../apps/console/server/lib/config.ts)
  113–114) ; `generate-secrets.sh` en tire 32 octets. La clé n'étant pas étirée, **la solidité du chiffrement
  dépend entièrement de l'aléa de ce secret** : un secret choisi à la main sort des hypothèses.
- Les clés JWKS ont une politique de rotation, livrée depuis la 0.17.22 (§ 11). `BETTER_AUTH_SECRET` n'a pas
  d'échéance : son changement suit une [procédure](../../exploitation/cles-de-jetons.md), sans outil de
  rechiffrement. L'authentification est suivie par [#68](https://github.com/pulsemyit/Palmi/issues/68).
- **Réserve.** La mise en œuvre du paquet amont reste à instruire par la relecture spécialisée. Ce tableau décrit des
  paramètres, il ne vaut pas revue de la bibliothèque.

## 6. Terminaison HTTPS de la console

Caddy est distinct de l'écouteur agents : autre certificat, autre pile TLS (`crypto/tls` de Go), autre
renouvellement.

- **Constaté dans l'image** : Caddy 2.11.9 construit avec Go 1.27.5 sans CGO, caddy-l4 0.1.3, certmagic 0.25.6.
- **Lu** : HTTP/1.1 et HTTP/2 seulement ; certificat ACME ou autorité interne selon le déploiement ; HSTS un
  an ; **aucune directive ne fixe versions, suites ou groupes**, qui sont donc les valeurs par défaut de ces
  versions.
- **Non constaté** : la négociation réelle et le certificat public d'un déploiement. Ils sont à relever sur la
  plate-forme d'évaluation.

## 7. Signature Authenticode de l'agent Windows

La signature n'est plus reportée : elle est décrite par
[l'ADR 0032](../../adr/0032-signature-agent-windows-azure-artifact-signing.md). Relevé sur `rmm-agent.exe` x86_64 de
la release `v0.17.20` :

| Élément | Valeur constatée |
|---|---|
| Format | PKCS#7, une seule signature, condensat SHA-256 |
| Condensat Authenticode | `95d2fb34f0873f280a97ddba7827ccd14fc499d0700953d849c97af131596201`, recalculé et retrouvé dans la signature |
| Signataire | `CN=PULSE MyIT, O=PULSE MyIT, L=Clisson, C=FR`, RSA 3072 |
| Validité | Du 22 au 25 décembre 2026 (certificat de courte durée) |
| Empreinte SHA-256 du certificat | `48729FC4D8CACB8FD1D497733F7917FDA159EDE0DE52ACC304E58DDAF58CF0B9` |
| Chaîne | `Microsoft ID Verified CS EOC CA 04` (RSA 4096), `Microsoft ID Verified Code Signing PCA 2021` (RSA 4096), racine Microsoft Identity Verification 2020 ; certificats signés en RSA/SHA-384 |
| Horodatage | Jeton RFC 3161, SHA-256, RSA |

- La chaîne et l'horodatage ont été validés par `verify.sh` (osslsigncode) dans le run de construction
  `r_oi9zxksjl9fob9gv`, vert avec sa garde de signature. La relecture présente n'a pas refait cette validation.
- Le certificat étant bref, la validité dans le temps repose sur l'horodatage.
- **L'agent ne contrôle pas Authenticode** : il n'importe pas `wintrust.dll`. Ce contrôle revient à Windows ou à
  l'administrateur. Depuis la 0.17.25, postérieure au commit relu, l'agent vérifie en revanche la signature
  Ed25519 détachée d'une mise à jour automatique ([ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)).
- Les rétrogradations sont admises comme moyen de reprise ([ADR 0007](../../adr/0007-auto-mise-a-jour.md),
  ligne 88). Si la cible retient l'authenticité d'éditeur, il faudra fixer l'anti-rejeu, l'exception de reprise
  et la rotation de la racine de publication.

## 8. Essais

Les essais marqués « ajouté » l'ont été pour cette fourniture. Tous ont été joués sous Linux, dans les jobs
`rust` ou `rust-db` du run `r_p4q8yfhc67r1e50h`, sauf deux groupes dont Sève reprend le résultat vert d'un job
antérieur, à entrées inchangées : `jwks-rotation.spec.ts` (`j_my2spiibltaq495v24`) et les scripts de sauvegarde
(`j_my2spiiflobhwzi0vl`).

| Cas | Résultat observé | Essais |
|---|---|---|
| Paramètres proposés et négociés | Ceux du § 3 ; certificat généré en ECDSA P-256/SHA-256 ; client limité à TLS 1.2 refusé | Ajoutés : `le_client_hello_ne_propose_que_les_parametres_attendus` ([tls.rs](../../../crates/agent/src/tls.rs)) ; `l_agent_et_la_passerelle_negocient_les_parametres_attendus`, `le_certificat_genere_est_en_ecdsa_p256_sha256`, `un_client_limite_a_tls_1_2_est_refuse` ([identity.rs](../../../crates/server-gateway/src/identity.rs)) |
| Mauvaise empreinte | Connexion coupée, rien n'est envoyé | `un_certificat_different_de_l_epingle_est_refuse_sans_rien_envoyer` ([connection.rs](../../../crates/agent/tests/connection.rs)) ; `l_agent_coupe_si_le_serveur_voit_un_autre_certificat` ([protocole](../../../crates/protocol/src/handshake.rs)) |
| Faux signataire | Refus des deux côtés | `une_signature_serveur_invalide_est_refusee_a_l_enrolement` ; `signature_invalide_interception_et_chemin_inconnu_refuses` ([passerelle](../../../crates/server-gateway/tests/handshake.rs)) ; `une_signature_d_agent_ne_vaut_pas_signature_de_serveur` |
| Rejeu | Une signature authentique d'une autre connexion est refusée, dans les deux sens | Ajoutés : `une_signature_serveur_rejouee_est_refusee`, `une_authentification_d_agent_rejouee_est_refusee`. Existant : `une_signature_rejouee_sur_une_autre_connexion_est_refusee` |
| Version de protocole | Refus avant le défi côté serveur, avant l'envoi du jeton côté agent | Ajoutés : `une_version_de_protocole_inconnue_est_refusee_avant_le_defi`, `une_version_de_protocole_inconnue_du_serveur_est_refusee_avant_le_jeton`. Existants : `une_version_inconnue_est_refusee`, `une_autre_version_est_refusee` |
| Panne d'aléa | `getrandom(2)` en erreur : aucune clé écrite, aucun message envoyé | Ajoutés : `sans_alea_aucune_cle_d_agent_n_est_creee`, `sans_alea_l_agent_n_envoie_rien_au_serveur` ([random_failure.rs](../../../crates/agent/tests/random_failure.rs)) |
| Clé corrompue | Refus, sans régénération silencieuse | `un_fichier_de_cle_tronque_est_refuse` ([agent](../../../crates/agent/src/keystore.rs)) ; `un_fichier_abime_est_refuse` ([format Windows](../../../crates/agent-windows/src/keystore.rs), protecteur factice) ; `une_cle_d_identite_corrompue_est_refusee`, `un_certificat_incomplet_n_est_pas_regenere` (serveur) |
| Jetons d'enrôlement | Expiré, révoqué, épuisé ou inconnu : refusé | `s5_jeton_expire_revoque_epuise_ou_inconnu_refuse` |
| JWT | `none`, algorithme symétrique, autre clé, émetteur ou audience faux : refusés | Tests de [verifier.rs](../../../crates/server-auth/src/verifier.rs) |
| Durée des jetons | Plus de 300 s, `iat` absent ou futur : refusés, pour l'API et le MCP | `duree_de_vie_plafonnee_pour_l_api_et_le_mcp` ; `duree_de_vie_et_date_d_emission_bornees` ([mcp.rs](../../../crates/server-auth/src/mcp.rs)) |
| Rotation et retrait d'une clé de jetons | Clé retirée refusée au plus tard à la borne du § 11, même JWKS illisible ; signal : refus immédiat, sans repli sur l'ancienne clé | `rotation_recouvrement_retrait_puis_redemarrage`, `cle_retiree_puis_panne_repetee_refusee_a_la_borne`, `invalidation_refuse_aussitot_la_cle_revoquee`, `invalidation_pendant_une_panne_ferme_l_acces` ; serveur complet : `sighup_revoque_a_chaud_les_cles_de_jetons`, `une_session_ouverte_avec_une_cle_volee_ne_survit_pas_a_sa_revocation` ([observabilite.rs](../../../crates/server/tests/observabilite.rs)) ; console : [jwks-rotation.spec.ts](../../../apps/console/tests/integration/jwks-rotation.spec.ts) |
| Renouvellement des identités du plan agent | Tableau des situations du § 11 | Fichiers `renouvellement_identites.rs` de l'agent et de la passerelle |
| Contenus signés de la transition (non branchés) | Une seule des deux signatures, un rôle échangé ou un champ modifié : refusé ; vecteurs fixes | Tests de [transition.rs](../../../crates/protocol/src/transition.rs) et de [ceremonie.rs](../../../crates/recovery/tests/ceremonie.rs) |

**Non joué, à ne pas présenter comme acquis :**

- aucun essai sur un Windows réel : DACL appliquées, DPAPI, lecture par un compte standard, blob DPAPI altéré ou
  copié sur une autre machine, restauration. La CI vérifie seulement que ce code compile et teste les règles
  SDDL et le format du fichier sous Linux ;
- panne d'aléa dans la passerelle et sous Windows : chemins lus seulement ;
- restauration sur pile vierge et perte ou compromission de clés (TEST-40 et TEST-41 du
  [plan](08-plan-evaluation-et-recette.md)) ;
- négociation HTTPS réelle de Caddy, et capture de la négociation de l'exe Windows livré ;
- exercice de révocation des clés de jetons sur la configuration candidate ;
- transition des identités du plan agent de bout en bout : elle n'est pas branchée dans le produit ;
- analyse formelle du protocole applicatif.

## 9. Binaires et dépendances examinés

Version 0.17.20. L'inventaire complet des composants, de même version, est dans
[19](19-inventaire-et-sbom.md) ; seules les bibliothèques cryptographiques sont reprises ici.

| Artefact | Run Sève | SHA-256 |
|---|---|---|
| `rmm-agent.exe` x86_64 | `r_oi9zxksjl9fob9gv` | `a80fc292c0ca7d53ac5494a2dc352ff6a0bc390d2875e913ef7c36f223913866` |
| `rmm-server` (ELF, extrait de l'image) | `r_il10r0aaz5nh8p9h` | `f17336c3ce13d7cd01df842db84793f5a826bb973abbefa9d262ae4a02bc3e94` |
| Images console et Caddy | `r_il10r0aaz5nh8p9h` | Voir les artefacts du run, conservés jusqu'au 22 janvier 2027 |

| Composant | Bibliothèques cryptographiques constatées dans l'artefact |
|---|---|
| Agent Windows | ring 0.17.14, rustls 0.23.46, rustls-webpki 0.103.17, tokio-rustls 0.26.6, curve25519-dalek 5.1.0 ; ni OpenSSL ni aws-lc |
| Serveur | Les mêmes, plus rcgen 0.13.2, scrypt 0.11.0, reqwest 0.12.28, hyper-rustls 0.27.10, sqlx 0.8.6 ; pas de liaison à OpenSSL |
| Console | Node 24.24.0 avec OpenSSL 3.5.10 intégré ; paquets du § 5 |
| Caddy | Go 1.27.5, golang.org/x/crypto 0.60.0, circl 1.6.5 ; quic-go présent, HTTP/3 désactivé |
| PostgreSQL | Image 17.12 figée ; sans TLS dans le déploiement Compose |

`ed25519-dalek 3.0.0`, `sha2 0.10.9`, `subtle 2.6.1`, `getrandom 0.3.4` et `zeroize 1.9.2` proviennent de
[Cargo.lock](../../../Cargo.lock). Le verrou contient aussi d'autres versions transitives de `getrandom`
(0.2.17, 0.4.3) et de `sha2` (0.11.2). Une version figée ne prouve pas l'absence de vulnérabilité : la revue
des avis de sécurité est à dater du gel, sur les artefacts alors retenus.

## 10. Hors périmètre, pour mémoire

Trois objets à ne pas confondre : la **signature d'un fichier** (authenticité), une **empreinte** (identifiant
ou intégrité) et un **conteneur de clé** (protection de la clé de signature).

| Plate-forme | Signature de fichier | Empreinte | Conteneur de clé |
|---|---|---|---|
| macOS | Mach-O signé par `rcodesign`, certificat interne RSA 3072 auto-signé en SHA-256, *hardened runtime* activé, **sans horodatage, Developer ID ni notarisation** ; algorithmes de la signature produite non relevés ([sign.sh](../../../build/agent-macos/sign.sh) 60–69) | SHA-1 du certificat, simple identifiant versionné | PKCS#12 en `PBE-SHA1-3DES`, MAC SHA-1 ([script](../../../tools/release/macos-signing-cert.sh) 64–77). Mécanismes anciens : à remplacer si la chaîne d'outils le permet, ou à justifier |
| Android | APK signé et vérifié par `apksigner` ; clé de production RSA 4096 d'après la fiche publique ; schémas de l'APK produit non relevés. L'application exige le même signataire et une version supérieure ([Updater.java](../../../android/src/fr/pulsemyit/rmm/Updater.java) 97–123) | SHA-256 du certificat, [versionnée](../../../build/agent-android/signing-cert.sha256) et comparée à la construction | Magasin de clés détenu par le mainteneur ; paramètres non relevés |
| Windows aarch64 | Produit par la même chaîne que x86_64 ; signature non examinée ici | — | Service de signature |
| Linux | Aucune signature de fichier, reportée ; depuis la 0.17.25, signature Ed25519 détachée du binaire de mise à jour ([ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)), pas des paquets `.deb` et `.rpm` | SHA-256 de téléchargement | — |

Sur macOS, Linux et Android, la clé d'identité de l'agent est un fichier protégé par ses droits ou par le bac
à sable de l'application, sans TPM, Secure Enclave ni Android Keystore.

## 11. Cycle de vie des clés

| Matériel | Création et stockage | Limite et suite |
|---|---|---|
| Identité agent Windows | Graine chiffrée par DPAPI, `agent.key.dpapi`, répertoire réservé à `SYSTEM` et aux administrateurs | Ne résiste pas à un attaquant déjà `SYSTEM`. Comportement réel à relever sur Windows (TEST-07) |
| Identité serveur | `server-identity.key`, 32 octets bruts, fichier `0600`, répertoire `0700` | Un fichier absent est régénéré au démarrage : restaurer avant de démarrer. Des droits trop larges produisent un avertissement, pas un refus |
| Clé et certificat TLS agents | `agent-tls.key` et `agent-tls.crt`, générés ou fournis | Les perdre ou les changer rompt l'épinglage du parc |
| Jeton d'enrôlement | Empreinte seule en base ; effacé de la configuration de l'agent après usage | Copies possibles dans les supports d'installation |
| Secret et clés de la console | § 5 | Restaurer la base sans le secret rend les valeurs chiffrées illisibles |
| Clés de sauvegarde | Clé privée `age` conservée hors du serveur ; clé de signature OpenSSH | Versions des outils, types et tailles de clés à figer sur la plate-forme |

### Renouvellement et révocation : plan agent

**Plan agent : état constaté le 23 décembre 2026 (version 0.17.20, issue
[#70](https://github.com/pulsemyit/Palmi/issues/70)).** Ce comportement est inchangé au commit relu. La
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

Ce qui est écrit : [transition.rs](../../../crates/protocol/src/transition.rs) construit et vérifie les contenus,
[`rmm-recovery`](../../../crates/recovery/src/main.rs) signe hors ligne. Chaque signature Ed25519 porte sur un rôle, un
octet nul et le SHA-256 d'un contenu de taille fixe ; les rôles diffèrent de ceux de la poignée de main. La clé de
secours est tirée par `getrandom` et passe par l'entrée et la sortie standard ; son chiffrement au repos revient à
`age`, hors du produit.

### Clés de jetons et cache JWKS

La politique est fixée par l'[ADR 0040](../../adr/0040-rotation-et-revocation-des-cles-de-jetons.md) :

| Situation | Délai maximal d'acceptation d'une clé retirée |
|---|---|
| Révocation d'urgence (`SIGHUP`) | immédiat à la réception du signal ; accès fermé si la relecture échoue |
| Retrait sans signal, JWKS lisible | 300 secondes (cycle du cache) |
| Retrait sans signal, JWKS illisible | 900 secondes depuis la dernière lecture réussie (réglable de 300 à 3600) |

Les clés Ed25519 tournent tous les 90 jours et restent publiées un jour de plus. Elles sont chiffrées au
repos par Better Auth 1.7.28 (XChaCha20-Poly1305, clé dérivée de `BETTER_AUTH_SECRET` par SHA-256), qui
protège de même les secrets TOTP et les codes de secours. Procédures de révocation, de changement de secret
et de restauration : [clés de jetons](../../exploitation/cles-de-jetons.md). Les JWT durent 300 secondes
avec 10 secondes de tolérance ; le vérificateur refuse une durée plus longue et exige la date d'émission,
pour l'API comme pour le MCP. Une session du relais ouverte avec une clé révoquée se ferme donc au plus
320 secondes après le signal ; le redémarrage la coupe aussitôt. L'exercice du runbook sur la
configuration candidate reste à mener.

- **Rotation.** Better Auth crée la clé suivante au premier jeton signé après l'échéance, sans la publier d'avance ; le
  serveur relit le JWKS quand il voit un `kid` inconnu, au plus une fois toutes les 30 s.
- **Expirer n'est pas révoquer.** Une clé compromise doit être supprimée de la base, puis le signal envoyé.
- **JWKS trop ancien ou illisible.** Au-delà de la borne, le serveur efface les clés et répond `503`.
- **Restauration.** Une base antérieure ramène une clé révoquée depuis : la procédure prévoit de la supprimer de nouveau.

## 12. Synthèse : mécanisme, paramètres, preuve, limite

| Mécanisme | Paramètres | Preuve | Limite |
|---|---|---|---|
| TLS agent | TLS 1.3, AES-256-GCM-SHA384, X25519, ECDSA P-256 | Essayé (négociation) ; constaté (TLS 1.2 absent de l'agent) | Essai sous Linux ; pas de capture depuis l'exe livré |
| Épinglage | SHA-256 du certificat DER | Essayé | Ni échéance, ni révocation ; dépend de l'amorçage ; renouvellement par intervention sur chaque poste |
| Authentification applicative | Ed25519, nonces de 32, transcription SHA-256 | Essayé : faux signataire, rejeu, version | Ne signe ni métadonnées ni jeton ; pas d'analyse formelle |
| Aléa | `ProcessPrng`, `BCryptGenRandom`, `getrandom(2)` | Constaté (imports) ; panne essayée sur le cœur commun de l'agent, sous Linux | Panne non jouée sous Windows ni dans la passerelle |
| Clé de l'agent | DPAPI et DACL | Lu ; imports constatés ; format essayé avec un protecteur factice | **DPAPI et DACL réels non joués** |
| Clé du serveur | Fichier `0600` en clair | Essayé (droits à la création, corruption) | Protection par le système de fichiers seul |
| Jetons d'enrôlement et de relais | 32 octets, SHA-256 conservé | Essayé | Copies hors base non couvertes |
| JWT | EdDSA seul, 300 s au plus ; clés de 90 jours ; cache de 300 s, 900 s au plus sans relecture | Essayé, révocation comprise | Exercice sur la configuration candidate à mener ; session de relais fermée au plus 320 s après le signal |
| Mots de passe | scrypt 16384/16/1 | Lu dans l'image livrée | Adéquation à apprécier |
| Second facteur | TOTP SHA-1, 6 chiffres | Lu dans l'image livrée | Réserve du § 5 |
| Chiffrement des secrets console | XChaCha20-Poly1305, clé SHA-256(secret) | Lu dans l'image livrée | Un seul secret pour plusieurs usages ; changement par procédure, sans rechiffrement |
| HTTPS console | Valeurs par défaut de Caddy et Go | Versions constatées | Négociation non relevée |
| Liaisons internes | HTTP et PostgreSQL en clair | Lu | Repose sur l'isolation de l'hôte |
| Authenticode | SHA-256, RSA 3072, RFC 3161 | Constaté ; chaîne validée à la construction | Non contrôlé par l'agent |
| Sauvegardes | `age`, signature OpenSSH | Essayé (scripts) | Outils de l'hôte non figés ; restauration réelle non jouée ici |

### Questions pour le CESTI

Au regard de PG-083 v3.00 et de CRY-P-01 v5.0 :

1. Quels mécanismes de ce tableau entrent dans l'analyse, et sous quelle forme la fourniture est-elle attendue ?
2. Faut-il restreindre les suites, groupes et schémas annoncés à ceux réellement utiles ? ChaCha20-Poly1305,
   X25519 et Ed25519 appellent-ils une justification particulière ?
3. La liaison par l'empreinte du certificat suffit-elle, ou une liaison à la session TLS est-elle attendue ?
4. Le premier contact, fondé sur l'épingle fournie par l'installeur, est-il recevable avec une hypothèse sur
   l'acheminement du paquet ?
5. Un certificat valide jusqu'en 4096, dont l'agent ignore l'échéance, est-il acceptable avec une procédure de
   renouvellement manuelle, ou la transition authentifiée de l'ADR 0041, non livrée, est-elle attendue ?
6. Les paramètres scrypt et TOTP (HMAC-SHA-1) de la bibliothèque sont-ils recevables en l'état ?
7. Une clé dérivée par simple SHA-256 d'un secret aléatoire de 32 octets, partagée entre plusieurs usages, est-elle
   acceptable, ou une séparation des clés est-elle attendue ?
8. Quelles preuves d'aléa sont attendues lorsque le produit s'appuie sur le générateur du système ?
9. DPAPI en portée `SYSTEM` est-il évalué, ou traité comme une hypothèse sur Windows ?
10. Les liaisons internes en clair sont-elles recevables avec une hypothèse d'hôte de confiance ?
11. L'absence de contrôle d'Authenticode par l'updater est-elle recevable, le serveur étant une autorité de
    confiance ?
12. L'absence de support post-quantique dans l'échange de clés appelle-t-elle une position écrite ?

## 13. Reste à produire

1. Relecture de ce document par une personne compétente en cryptographie, puis revue par un mainteneur et un
   responsable sécurité.
2. Sur le Windows retenu : DACL et DPAPI réelles, clé corrompue, copie de la clé vers une autre machine,
   restauration, capture de la négociation de l'exe livré.
3. Sur la plate-forme d'évaluation : négociation HTTPS, certificats publics, versions des outils de sauvegarde,
   restauration sur pile vierge.
4. Exercice de révocation des clés de jetons, et suite de la transition des identités (#70).
5. Reprise de tous les relevés sur les binaires gelés et le profil CSPN, lorsqu'il existera.
6. Décisions issues des réponses du CESTI, sans annoncer comme livrées des mesures qui ne le sont pas.
