# ADR 0032 — Agent Windows signé par Azure Artifact Signing (profil `pulsemyit-public`)

- **Statut** : accepté (chaîne essayée à chaque construction avec une autorité jetable et le vrai
  serveur d'horodatage ; **voie Azure à prouver sur `main`** par le premier run qui reçoit les secrets,
  voir « Preuve » ci-dessous)
- **Date** : 2026-12-10
- **Issue** : #141 (suite de #39, point d'accroche de la signature, et #40, outils figés)
- **Lot** : 8 (signature de code), **pour Windows** ; Linux reste non signé.

## Question

`rmm-agent.exe` (x86_64 et aarch64) était livré non signé (lot 8 reporté) : Windows affiche « éditeur
inconnu » et SmartScreen peut bloquer un fichier téléchargé. L'identité de PULSE MyIT est validée par
Microsoft pour **Azure Artifact Signing** (ex-Trusted Signing). Comment signer en Authenticode
« Public Trust » depuis la chaîne actuelle (compilation croisée sous Linux, image Docker sur un runner
Sève), sans secret dans le dépôt, l'image ou les journaux ?

## Ce qui est en place côté Azure (10/12/2026, hors dépôt)

- Compte `pulsemyit-signing` (North Europe, offre Basic : 5 000 signatures par mois, facturées au compte),
  point d'accès `https://neu.codesigning.azure.net/`.
- Profil Public Trust **`pulsemyit-public`**, sujet `CN=PULSE MyIT, O=PULSE MyIT, L=Clisson, C=FR`
  (validation d'identité valable jusqu'au 07/03/2029). Certificats feuilles de quelques jours, renouvelés
  par Azure : **l'horodatage est obligatoire**.
- Application Entra `rmm-ci-signing`, seul rôle « Artifact Signing Certificate Profile Signer » sur le
  compte ; aucun humain n'a ce rôle.
- Secrets Sève du dépôt, usage `livraison` : `RMM_WINDOWS_SIGNING_TENANT_ID`,
  `RMM_WINDOWS_SIGNING_CLIENT_ID`, `RMM_WINDOWS_SIGNING_CLIENT_SECRET`. Le secret client **expire** le 12
  (lecture la plus probable : 12/12/2026, à confirmer dans Entra) : `binaires-agent.md` § 3.

## Test réel (runners Sève, 10/12/2026)

1. **Réseau pendant un `docker build`** sur un runner `[linux, docker, amd64]` (run
   `r_zgn1ojaw8cioycxk`) : `login.microsoftonline.com` (302), `neu.codesigning.azure.net` (403 sans
   jeton) et `timestamp.acs.microsoft.com` **en HTTP** (200, port 80 ouvert) sont joignables. La
   remarque de l'ADR 0017 (serveur d'horodatage d'Apple en HTTP fermé) ne vaut plus : la signature se
   fait **dans l'image**, sans changement d'infrastructure.
2. **jsign 7.6** : avec `--storetype TRUSTEDSIGNING`, il lit les identifiants dans `AZURE_TENANT_ID`,
   `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` (des valeurs bidon donnent « Unable to get the Azure API
   access token », leur absence « Azure credentials are missing from the environment variables »). Pas
   besoin de curl ni de jeton OAuth2 à la main : on évite de manipuler le jeton et de le passer en
   `--storepass` (la forme `--storepass <tenant>|<client>|<secret>` est **interdite**, S11).
3. **osslsigncode** : la 2.9 de Debian trixie **refuse** les horodatages de
   `timestamp.acs.microsoft.com` (« Timestamp Server Signature verification: failed ») **et sort en 0**
   quand même (mtrojnar/osslsigncode#509). La **2.16** (binaire officiel, 13/11/2026) les vérifie,
   CRL de l'autorité d'horodatage comprise (téléchargée en HTTP), et sort en 1 sur une chaîne refusée.
   Son option `-ignore-cdp` fait échouer la vérification de l'horodatage : non utilisée.
4. **Chaînes** : l'horodatage d'ACS remonte à « Microsoft Identity Verification Root Certificate
   Authority 2020 » (SHA-1 `F40042E2…BFA2`), racine aussi de la chaîne Public Trust d'Artifact Signing.
   Elle est **absente** du magasin de certificats de Debian : elle est versionnée dans le dépôt et
   passée explicitement à osslsigncode.

## Options

| Option | Verdict |
|---|---|
| Signer hors de l'image (job séparé sur les binaires extraits) | Écarté : le réseau est ouvert pendant le build ; le manifeste doit être calculé après la signature (CDC §4.3 mécanisme 8), donc dans l'image. |
| `signtool` (Windows) | Écarté : aucun runner Windows. |
| jsign + jeton obtenu par curl, passé en `--storepass` | Écarté : le jeton se retrouverait dans la ligne de commande de Java. |
| **jsign 7.6 (identifiants par l'environnement) + osslsigncode 2.16 pour vérifier** (retenu) | Signature et vérification par deux outils indépendants ; versions figées, archives vérifiées par SHA-256. |

## Décision

1. **Image** (`build/agent-windows/Dockerfile`), après la compilation : JRE 21 de Debian, `jsign` 7.6
   (jar) et `osslsigncode` 2.16 (binaire Linux officiel), versions figées et SHA-256 vérifiés (#40).
   *Correction du 2026-12-24 (issue #291)* : ces outils et les secrets sont dans une étape `sign` neuve,
   partie de l'image de base épinglée, qui ne reçoit de la compilation que les binaires à signer. Les
   scripts de construction des dépendances tournaient en root dans le système de fichiers qui recevait
   ensuite les secrets.
2. **Configuration publique** `build/agent-windows/signature-azure.conf` : point d'accès, compte,
   profil, signataire attendu (`PULSE MyIT`), serveur d'horodatage, SHA-256 de la racine versionnée
   `microsoft-identity-verification-root-2020.pem`. **Sa présence active la signature** (points 6 et 7).
3. **Secrets** : les trois secrets Sève sont montés par BuildKit (`azure_tenant_id`, `azure_client_id`,
   `azure_client_secret`), le temps de la seule étape de signature, absents de l'image et de son
   historique ; jamais en `build-args`. `SIGNING_ID` (public : empreinte de la configuration) entre dans
   la clé de cache, pour qu'une construction signée ne reprenne jamais l'étape d'une construction sans
   secrets. Secrets incomplets (1 ou 2 sur 3) : construction refusée.
4. **`sign.sh`** (SIGN_COMMAND) : `jsign --storetype TRUSTEDSIGNING --keystore neu.codesigning.azure.net
   --alias pulsemyit-signing/pulsemyit-public --tsaurl http://timestamp.acs.microsoft.com --tsmode RFC3161
   --replace`, identifiants en variables d'environnement du seul processus Java, lus depuis des copies
   dans un dossier 0700 effacé en sortie ; la sortie de jsign n'est affichée qu'après masquage des trois
   valeurs (une erreur Entra cite le locataire et le client).
5. **`verify.sh`** (VERIFY_COMMAND, obligatoire, issue #39) : `osslsigncode verify` avec la **seule**
   racine Microsoft Identity Verification 2020 pour la chaîne et pour l'horodatage, et exige, en plus du
   code de sortie, une seule signature, « Signature verification: ok », « Timestamp Server Signature
   verification: ok », la conclusion « Succeeded », et un signataire dont le CN est **exactement**
   `PULSE MyIT` (un seul CN). Un certificat « CN=PULSE MyIT » qui ne chaîne pas à la racine Microsoft
   est refusé, comme tout autre signataire chaîné à elle. On ne fige pas l'empreinte de la feuille :
   Azure la renouvelle tous les quelques jours.
6. **Workflow** `agent-windows.yml` : construction signée si les trois secrets sont remis au run, sinon
   non signée et **verte** (manifeste `"signing": "none"`), comme `agent-macos.yml`. Le run du tag reçoit
   les secrets de livraison réservés à aucun environnement (ci.md § 5). *Correction du 2026-12-16
   (issue #50)* : la nuit et le push sur `main` ne signent plus. Ils passent par le job `verification`,
   qui ne cite aucun secret de signature (construction non signée, garde `check-dist.sh livre`) ; un
   secret client expiré se voit au tag ou à la demande, plus le lendemain. **Au tag**, une garde (`check-dist.sh signe`) **échoue** si les binaires ne sont pas signés
   par Azure : jamais de release Sève (`agent-windows-x86_64`, `-aarch64`) d'un exe non signé.
7. **Manifeste** : `signed` inchangé, plus `signing` = `"azure"` (sign.sh), `"custom"` (secret BuildKit
   `signing`, point d'accroche générique conservé et prioritaire) ou `"none"`. **Publication** :
   `tools/release/publish-agents.mjs` refuse, tant que `signature-azure.conf` existe, un manifeste
   Windows qui n'est pas `signed: true` et `signing: "azure"` (le script local de publication l'appelle).
8. **Essai à chaque construction** (`essai-signature.sh`), secrets ou non : autorité et certificat
   jetables, jsign sur une copie du vrai `rmm-agent.exe`, horodatage par le vrai serveur d'ACS ;
   `verify.sh` doit accepter cette signature avec l'autorité jetable, et la refuser avec la racine
   Microsoft, avec un autre CN attendu, sur le binaire non signé et sans horodatage. Effet : une
   construction dépend désormais de `timestamp.acs.microsoft.com` et de la CRL de Microsoft, comme la
   signature elle-même.
9. **Binaire de recette** (`agent-windows-recette.yml`) : **non signé**. Il échoue exprès sous le
   gestionnaire de services et ne doit jamais ressembler à un binaire livré ; le signer consommerait
   des signatures pour rien.

## Conséquences

- Désactiver la signature = supprimer `signature-azure.conf` (décision tracée) : la garde du tag et
  celle de la publication tombent avec lui.
- Un tag `v*` sans les secrets (secret client expiré, révoqué) est **rouge** : renouveler le secret
  (`seve secrets set`, entrée standard) puis relancer le run du tag.
- **Réputation SmartScreen** : Authenticode ne la donne pas d'emblée ; elle s'acquiert avec le temps et
  ne concerne que les fichiers téléchargés par un navigateur (Mark-of-the-Web). Un agent poussé par GPO,
  Intune ou script n'est pas concerné.
- **Hors périmètre** : la vérification de la signature par l'agent lui-même à la mise à jour
  (`SignaturePolicy`, `crates/agent/src/update/mod.rs`, issue #39) reste `Disabled` (décision du
  commanditaire du 2026-12-07 : pas de politique `Required` tant que Linux n'est pas signé).
  **Mention du 26 décembre 2026** : depuis la 0.17.25, l'agent vérifie une signature détachée des mises à jour,
  distincte d'Authenticode ([ADR 0044](0044-signature-detachee-des-mises-a-jour.md)).
- Licences : jsign (Apache 2.0) et osslsigncode (GPL 3) sont des **outils de construction**, ni liés ni
  redistribués (absents de l'image finale) : rien à ajouter à `NOTICE`.

## Preuve

- Sur la branche (sans secrets : un `seve ci dispatch` refuse une branche de tâche) : image complète
  construite par un job temporaire, voie non signée et essai de signature verts, manifeste
  `"signing": "none"` refusé par `check-dist.sh signe` ; tests de `build/agent-windows/tests/ci.sh`
  (verify.sh sur la vraie sortie d'osslsigncode 2.16, masquage et absence des secrets en argument dans
  sign.sh) et de `publish-agents.test.mjs`.
- **À faire après l'intégration, avec l'accord du commanditaire** : `seve ci dispatch agent-windows.yml`
  sur `main` (secrets remis) ; attendu : journal « signature : azure », `verify.sh` « signature vérifiée :
  CN=PULSE MyIT… », manifeste `"signing": "azure"`, puis sous Windows *Propriétés › Signatures
  numériques* : « PULSE MyIT », horodatage présent. Si `verify.sh` refuse le sujet réel (attributs
  inattendus), corriger `verify.sh` à partir du journal, jamais en élargissant le signataire accepté.
