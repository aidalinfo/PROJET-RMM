# ADR 0017 — Agent macOS signé par un certificat de signature de code interne et stable

- **Statut** : accepté (chaîne vérifiée en CI avec un certificat jetable ; **certificat de production
  à générer et déposer par un humain**, puis recette TCC sur un Mac)
- **Date** : 2026-11-30
- **Lot** : 8 (signature de code), **pour macOS seulement** ; lot 10, phase 2 (bureau distant, ADR
  0019). Windows : inchangé (agents non signés, lot 8 reporté, `binaires-agent.md`).

## Question

Le bureau distant macOS exige deux autorisations TCC (« Enregistrement de l'écran »,
« Accessibilité ») accordées par un clic au binaire de l'agent. Un binaire non signé (ou signé ad hoc
par l'éditeur de liens) est identifié par TCC par l'empreinte de son code (cdhash), qui change à
chaque version : chaque mise à jour ferait perdre les autorisations sur tous les Mac. Comment signer
l'agent macOS pour que TCC le reconnaisse d'une version à l'autre, **sans adhésion à l'Apple
Developer Program** (lot 8 reporté), avec la chaîne actuelle (compilation croisée sous Linux) ?

## Options étudiées

| Option | Verdict |
|---|---|
| Rester non signé | Écarté : autorisations TCC perdues à chaque mise à jour (§ 4 de `agent-macos.md`). |
| Developer ID + notarisation | Écarté par le commanditaire pour l'instant (adhésion Apple, lot 8 reporté). Le point d'accroche `NOTARIZE_COMMAND` reste en place. |
| **Certificat de signature de code interne, auto-signé, stable** (retenu) | TCC enregistre l'**exigence désignée** du binaire, qui pour un certificat hors Apple vaut `identifier "fr.aidalinfo.rmm-agent" and certificate leaf = H"<SHA-1 du certificat>"` : elle ne dépend pas du cdhash, donc pas de la version. Gatekeeper avertit toujours (pas de Developer ID) : **accepté**, l'installation reste celle du § 3 (retrait de la quarantaine). |

Outil : **`rcodesign`** (apple-codesign, libre, Rust) signe un Mach-O universel depuis Linux à partir
d'un `.p12`. Épinglé dans l'image de construction (version 0.29.0, archive vérifiée par son SHA-256
publié), comme zig.

## Décision

1. **Le certificat** : RSA 3072, auto-signé, 10 ans, `extendedKeyUsage = critical, codeSigning`,
   `CA:FALSE`. Généré **une fois**, par un humain, sur un poste de confiance, par
   `tools/release/macos-signing-cert.sh` (OpenSSL 3 ; fichiers 0600 ; mot de passe lu dans un fichier
   ou sur l'entrée standard, jamais en argument) ; le `.p12` et son mot de passe sont gardés hors
   ligne. **Le même certificat sert à toutes les versions** : le renouveler (ou le perdre) fait perdre
   les autorisations TCC sur tous les Mac.
2. **Les secrets** : deux secrets Sève du dépôt, d'usage `livraison` : `RMM_MACOS_SIGNING_P12` (le
   `.p12` en base64, une ligne) et `RMM_MACOS_SIGNING_P12_PASSWORD`. L'empreinte SHA-1 du certificat,
   publique, est versionnée (`build/agent-macos/signing-cert.sha1`) : Sève refuse tout secret dans
   `build-args` (correction du 2026-11-30, première construction signée). Valeurs déposées par l'humain sur l'entrée standard de `seve
   secrets set`. Ils ne sont remis qu'aux runs de livraison (`seve ci dispatch agent-macos.yml` sur
   `main`) ; un tag `v*` et la construction de nuit n'en reçoivent pas : binaire non signé.
   *Correction du 2026-12-02* : les runs du tag et de la nuit les reçoivent (secrets réservés à aucun
   environnement ; constaté aux tags `v0.3.3`, `v0.4.0` et aux nuits de décembre 2026) : leur binaire est signé.
   *Correction du 2026-12-16 (issue #50)* : la construction de nuit passe par un job à part, `nightly`, qui
   ne cite aucun secret de signature : non signée, le `.p12` n'est plus déchiffré chaque nuit. Seuls le
   tag (commit de `main`, sinon run `untrusted` sans secret) et `seve ci dispatch` sur `main` signent.
3. **La signature** : `agent-macos.yml` passe le `.p12` et son mot de passe à `seve/docker-build`
   (montages BuildKit `RUN --mount=type=secret`, absents de l'image et de son historique) et
   l'empreinte comme argument de construction `SIGNING_CERT_SHA1` : BuildKit **ignore le contenu des
   secrets dans sa clé de cache**, l'empreinte y entre, si bien qu'une construction signée ne
   réutilise jamais une étape faite sans les secrets. Le Dockerfile ne pose `SIGN_COMMAND =
   build/agent-macos/sign.sh` que si **les deux** fichiers secrets sont présents et non vides ;
   `sign.sh` refuse un `.p12` dont le certificat n'a pas l'empreinte attendue. Sinon : construction verte, binaire **non signé** (signature ad hoc de l'éditeur de liens
   sur arm64), journal « signature DÉSACTIVÉE : secrets absents ». `sign.sh` décode le `.p12` dans un
   dossier 0700 effacé en sortie et appelle `rcodesign sign --binary-identifier
   fr.aidalinfo.rmm-agent --timestamp-url none` (pas d'horodatage : inutile sans notarisation, et le
   serveur d'Apple est en HTTP, fermé sur les runners ; pas de *hardened runtime*, exigé seulement
   pour la notarisation). **Révisé par l'ADR 0033 (issue #52, 16/12/2026)** : `sign.sh` pose
   désormais le drapeau `runtime` (`--code-signature-flags runtime`) et `verify.sh` l'exige ; le
   binaire porte les autorisations TCC, il ne doit pas charger de code étranger.
4. **Le manifeste** garde `signed` (signature posée ou non) et `notarized` (toujours `false`), et
   gagne `signing` (`"internal"`, `"custom"` pour une `SIGN_COMMAND` explicite, `"none"`) et
   `signing_certificate_sha1`. Pour publier un agent macOS signé, prendre l'artefact d'un dispatch
   sur `main` et vérifier `"signing": "internal"` (`release.md`, étape 7).
5. **Garde-fous inchangés** : `finalize.sh` refuse toujours un binaire qui lie un framework, une
   `SIGN_COMMAND` qui ne modifie pas le binaire, une notarisation sans signature.

## Vérification

- **En CI (construction macOS)** : la chaîne de signature est jouée à chaque construction avec un
  **certificat jetable** généré dans l'image par `macos-signing-cert.sh` (jamais conservé) : le
  `.p12` produit est accepté par `rcodesign`, l'identifiant `fr.aidalinfo.rmm-agent` est posé sur les
  deux tranches, un `.p12` d'un autre certificat est refusé. Sans les secrets, la construction reste
  verte (binaire non signé), vérifié dans les runs de tâche. Le binaire livré n'est signé que par le certificat de production (secrets).
- **Non vérifié en CI** : la reconnaissance par TCC sur un Mac (recette, `agent-macos.md` § 10.2,
  étapes 5 et 6 : `codesign -d -r-`, mise à jour sans nouveau clic).

## Conséquences

- `CLAUDE.md` et la documentation : « agents non signés, lot 8 reporté » devient « Windows non
  signé ; macOS signé par un certificat interne, sans Developer ID ni notarisation ».
- Gatekeeper : un binaire téléchargé par un navigateur reste bloqué au premier lancement (retrait de
  la quarantaine, § 3.2) ; un MDM ne peut toujours pas l'autoriser par un profil PPPC fondé sur un
  Developer ID *(à confirmer : un PPPC peut désigner une exigence de code quelconque, y compris ce
  certificat, pour l'accessibilité)*.
- Expiration dans 10 ans : un nouveau certificat signifie de nouvelles autorisations TCC partout ;
  à planifier comme un changement de version majeure.
