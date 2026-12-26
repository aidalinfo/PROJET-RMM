# Preuves des comparatifs « PALMI vs X » (PR #215, issue #212)

Dossier préparé le 18/12/2026 pour la nouvelle relecture juridique de Maître Moussa. **Index : [INDEX.md](INDEX.md)** (affirmation → source → fichier → contrôle).

## Sources disparues ou modifiées (contrôle du 18/12/2026)

Contrôle fait le 18/12/2026 : accès à chacune des 27 sources concurrentes, des 20 pages du site PALMI et des 7 pages de release, puis comparaison de ce que le texte relu en cite (guillemets, prix, chiffres, dates) avec la page du 18/12.

| État | Sources |
|---|---|
| **Disparue (404)** | Aucune. |
| **Redirigée** | Une seule : `rustdesk.com/pricing` → `rustdesk.com/pricing/` (barre finale ajoutée, même page). |
| **Accès limité mais capturée** | NinjaOne, 7 pages : HTTP 403 pour un client simple (`curl`), contenu complet rendu par Chrome et capturé. |
| **Modifiée depuis le texte relu** | **Aucune détectée côté concurrents** : toutes les citations et tous les chiffres du texte (parrainage Tactical RMM 55 $ à 850 $, crédits et formules TeamViewer, 11,88 $ et 20 appareils RustDesk, 1,50 $ à 3,75 $ et 100 000 appareils NinjaOne, étoiles GitHub 136 k et 7,9 k, article MCP TeamViewer du 24/09/2026) se retrouvent dans les pages du 18/12. Limite : il n'existe pas de capture du 17/12 ; toutes les sources ont été capturées le 18/12/2026 (date de création des PDF), et les pages affichent « vérifié le 18/12/2026 ». |
| **Modifiée côté PALMI** | **Version** : le texte relu citait **0.16.0** ; la version publique est **0.17.0** (publiée le 17/12/2026). Les pages citent maintenant la version publique (suivie automatiquement, `site/agents.mjs`) ; les affirmations qui l'accompagnent restent vraies, preuves `agents/v0.17.0-*` et INDEX § 4. Changement de version dans un texte relu : à valider par la relecture. |

### Affirmations PALMI modifiées le 18/12 suite à la relecture juridique et aux décisions de Killian

| Affirmation | Décision | Preuve |
|---|---|---|
| « Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client. » | Remise (FR et EN) sous cette forme unique (décision de Killian, 18/12) : lignes Prix de TeamViewer et NinjaOne, ligne IA / MCP, listes « Quand choisir », FAQ | page Tarifs mise à jour par #242 / #243 : en ligne depuis la 0.17.5, recapturée le 18/12 (`palmi-mention-mcp/`) |
| « Sans frais de licence » / « gratuit » | **Limité à l'auto-hébergement** : « sans frais de licence (AGPL-3.0) » ; plus de « gratuit » seul ; les mentions « infrastructure, exploitation et support à votre charge » sont retirées (aucune source) | fichier `LICENSE` du dépôt (GNU AGPL v3) |
| « Intel AMT ne figure pas parmi les fonctions publiées de PALMI » (absence non démontrable) | **Retirée**, avec la question FAQ MeshCentral correspondante ; reste « MeshCentral le prend en charge » | documentation MeshCentral |
| « L'agent macOS n'est pas notarisé par Apple » | **Conservée** | page publique `palmi/p15` (Sécurité : « sans Developer ID ni notarisation »), `docs/exploitation/agent-macos.md`, `docs/adr/0017-signature-agent-macos.md`, page de release `agents/v0.17.0-macos.pdf` |
| Colonne PALMI, ligne IA / MCP (précision de Killian) | Via le serveur MCP, un agent IA lit le parc, propose des scripts et peut ouvrir une session de dépannage visuel (prise en main de 5 à 30 minutes, suivie en direct) ; rien ne s'exécute sans validation humaine dans la console ; l'agent n'agit pas seul | `palmi/p12` (FR, tableau « Actions possibles d'un agent IA »), `palmi/p21` (EN) |

### Relecture « orange » du 18/12 (Maître Moussa) : ce qui a changé

- IA / MCP (TeamViewer, NinjaOne) : « peut lire le parc et proposer des scripts, dont l'exécution nécessite une validation humaine dans la console. Il peut aussi demander une session de dépannage visuel de 5 à 30 minutes, suivie en direct, qu'une personne doit accepter dans la console avant qu'elle démarre. » (FR et EN). Règle écrite dans le code (`desktop.rs:2-3`), ajoutée à la page publique Agents IA par cette PR (décision de Killian, 18/12) ; la page n'est publique qu'après l'intégration : à recapturer.
- Migration (six pages) : formule de précaution mot pour mot.
- « Sans port entrant » remplacé par « sans port à ouvrir chez le client » (formule de la source).
- Mention MCP : `MENTION_MCP` de la page Tarifs (#242, intégré dans `main`), importée par le générateur ; passages relevés dans `palmi/repo-mention-mcp-2026-12-18.txt`. En ligne depuis la 0.17.5, recapturée le 18/12 sur les 4 pages (`palmi-mention-mcp/`).
- Version : le texte source garde 0.16.0 ; les pages générées affichent 0.17.0 (contrôle en INDEX §3 ter).

### Points restant à trancher

La preuve ligne à ligne est dans `PREUVES-LIGNE-A-LIGNE.md` (extraits mot pour mot, contrôlés par recherche dans les fichiers). Restent : (1) la phrase d'acceptation de la session par une personne, prouvée par le code et un test du dépôt (INDEX § 1, ligne 2), la page Agents IA publique n'ayant cette phrase qu'après l'intégration de cette PR ; (2) pas de captures de la console de démo ; (3) archive horodatée par un tiers non faite.

## Contenu

| Dossier | Contenu | Fichiers |
|---|---|---|
| `PREUVES-LIGNE-A-LIGNE.md` | **Preuve de chaque affirmation des cinq comparatifs, FR et EN** : extrait exact, fichier, URL, date de consultation, offre ou version, verdict, suite donnée (corrigée ou retirée) | 1 fichier |
| `atera/` | **Hors site, conservé pour plus tard** : relevé texte manuel des 2 sources Atera (18/12/2026 10:05 UTC, navigateur normal, sans PDF ni horodatage tiers). Atera est reporté (décision de Killian, 18/12) : aucune page publiée, aucune ligne dans l'INDEX | 1 fichier |
| `concurrents/` | Pages citées comme sources dans les 10 pages (Tactical RMM, TeamViewer, MeshCentral, RustDesk, NinjaOne) | un fichier d'extraits par page (voir « Originaux ») |
| `palmi-en/` | Captures du 18/12/2026 des 20 pages anglaises `/en/` de palmi-project.org (PDF + texte), pour rapprocher la colonne PALMI anglaise de sources anglaises (INDEX §3 bis) | 40 fichiers |
| `palmi/` | Pages du site public https://palmi-project.org/ qui portent les fonctions et conditions PALMI citées | 21 pages (dont la page anglaise /en/features/ai-agents/) : PDF + texte extrait |
| `agents/` | Pages de release publique des agents 0.16.0 (Sève), une par canal (Windows x64/arm64, Linux .deb/.rpm, x86_64, aarch64, macOS, Android) | 7 pages : PDF + texte extrait |

Pour `palmi/`, `palmi-en/` et `agents/`, chaque `.pdf` est l'impression de la page rendue par Google Chrome sans interface le 18/12/2026 entre 08:31 et 08:40 UTC ; le `.txt` est le texte de la même page, sur lequel portent les contrôles. Les empreintes SHA-256 se recalculent avec `shasum -a 256`.

Pour `concurrents/`, le dépôt ne garde que les passages cités (`../README.md`) : les PDF et les textes complets, imprimés et extraits de la même façon, sont conservés à part.

## Originaux des pages d'autres éditeurs

L'empreinte est celle de l'original, pas celle du fichier d'extraits.

| Original | Source | Capture | SHA-256 |
|---|---|---|---|
| `concurrents/c01-docs-tacticalrmm-com.pdf` | https://docs.tacticalrmm.com/ | 2026-12-18 09:31 CET (création du PDF) | `e01ba9bb59037387b998572d159ff6b5588df03bd8cadbf5b0b608ac33a56ce2` |
| `concurrents/c01-docs-tacticalrmm-com.txt` | https://docs.tacticalrmm.com/ | 2026-12-18 09:31 CET (création du PDF) | `ab8775d4d29a48cc8defc8425b5c5ac3b1fdc686d08b65c970772d7dd86b6631` |
| `concurrents/c02-docs-tacticalrmm-com-license.pdf` | https://docs.tacticalrmm.com/license/ | 2026-12-18 09:31 CET (création du PDF) | `5ebaccc052e98f5c46064749a448e84d143c0dd825cc935231af63e29998a296` |
| `concurrents/c02-docs-tacticalrmm-com-license.txt` | https://docs.tacticalrmm.com/license/ | 2026-12-18 09:31 CET (création du PDF) | `95e13db4f1e7e2f57bc4dd8747a6eed352b16e601267546a14eeec851cc94f60` |
| `concurrents/c03-docs-tacticalrmm-com-sponsor.pdf` | https://docs.tacticalrmm.com/sponsor/ | 2026-12-18 09:31 CET (création du PDF) | `06dae9db20b853f4be32dc95404850afd1eee3c70cbc4522c5c82cb78b704f66` |
| `concurrents/c03-docs-tacticalrmm-com-sponsor.txt` | https://docs.tacticalrmm.com/sponsor/ | 2026-12-18 09:31 CET (création du PDF) | `65d157b858483897d84e6ecf34a80dac6c1ec1b769b029352212c2d14d2a1206` |
| `concurrents/c04-docs-tacticalrmm-com-functions-permissions.pdf` | https://docs.tacticalrmm.com/functions/permissions/ | 2026-12-18 09:31 CET (création du PDF) | `9cc37cc918eeace6229d49bf553b13bd9157cc773ab92e5bc05003d37412f043` |
| `concurrents/c04-docs-tacticalrmm-com-functions-permissions.txt` | https://docs.tacticalrmm.com/functions/permissions/ | 2026-12-18 09:31 CET (création du PDF) | `f507424d0771438c911be74fe8cce7121c509b4c46b43a3a988a7ee95dc87ef7` |
| `concurrents/c05-teamviewer-com-fr-pricing-overview.pdf` | https://www.teamviewer.com/fr/pricing/overview/ | 2026-12-18 09:31 CET (création du PDF) | `a5b931bd96bb7127cf74f448c87d73cce29708237e1970cead210888af5f3f48` |
| `concurrents/c05-teamviewer-com-fr-pricing-overview.txt` | https://www.teamviewer.com/fr/pricing/overview/ | 2026-12-18 09:31 CET (création du PDF) | `514bf670b132570c002e18366979e882dddf1c7533002ea49e8aebbeb80657fb` |
| `concurrents/c06-teamviewer-com-fr-legal-eula.pdf` | https://www.teamviewer.com/fr/legal/eula/ | 2026-12-18 09:31 CET (création du PDF) | `aec4b672366282ca319ec27cfbc251cf12641e7358233c3265bb3e9d1a7ff1f1` |
| `concurrents/c06-teamviewer-com-fr-legal-eula.txt` | https://www.teamviewer.com/fr/legal/eula/ | 2026-12-18 09:31 CET (création du PDF) | `4346ae2312d974b1f2740b46928be0574cff7ae7659343e535c054766cd61da5` |
| `concurrents/c07-teamviewer-com-en-global-support-knowledge-base-teamviewer-classic-mod.pdf` | https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/modules/quicksupport/ | 2026-12-18 09:31 CET (création du PDF) | `e0d3af73bb1cc13bdf0c292fe9eff213bbd29d171101a004e6be0ef78d953571` |
| `concurrents/c07-teamviewer-com-en-global-support-knowledge-base-teamviewer-classic-mod.txt` | https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/modules/quicksupport/ | 2026-12-18 09:31 CET (création du PDF) | `9ab79a0ffcbc0c99c11b80861377a1183d5c02bcfd214720941cfd64d6beb1d0` |
| `concurrents/c08-teamviewer-com-en-global-support-knowledge-base-teamviewer-classic-mob.pdf` | https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/mobile/ios/share-the-screen-on-your-ipad-iphone/ | 2026-12-18 09:31 CET (création du PDF) | `9517b999392c8f4c3300d7e371342d3e8d839a10cc57d45afd3e3424006858fc` |
| `concurrents/c08-teamviewer-com-en-global-support-knowledge-base-teamviewer-classic-mob.txt` | https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/mobile/ios/share-the-screen-on-your-ipad-iphone/ | 2026-12-18 09:31 CET (création du PDF) | `1da216c21d2130ee74488b940f82091daebe0bb05f43f9ec0036072ca87babb8` |
| `concurrents/c09-teamviewer-com-en-insights-introducing-teamviewer-model-context-protoc.pdf` | https://www.teamviewer.com/en/insights/introducing-teamviewer-model-context-protocol-integration/ | 2026-12-18 09:31 CET (création du PDF) | `8e5c23839c84fc2447c28d04517efc3dc14b8c62e16ae16ed8b5458c9c840025` |
| `concurrents/c09-teamviewer-com-en-insights-introducing-teamviewer-model-context-protoc.txt` | https://www.teamviewer.com/en/insights/introducing-teamviewer-model-context-protocol-integration/ | 2026-12-18 09:31 CET (création du PDF) | `795501c3d83bc60f17aa29ed74ce498f788f7f03d3c946cd6e4f68a98d5244eb` |
| `concurrents/c10-github-com-ylianst-meshcentral.pdf` | https://github.com/Ylianst/MeshCentral | 2026-12-18 09:31 CET (création du PDF) | `a055c428cbf583065bf36f55de72bc1690e8cbcfffdc42955bdecbac731077c5` |
| `concurrents/c10-github-com-ylianst-meshcentral.txt` | https://github.com/Ylianst/MeshCentral | 2026-12-18 09:31 CET (création du PDF) | `d51572352508e26edfdf20800d41b93fa9a4a409082fc5c39e3ba88ff1967899` |
| `concurrents/c11-docs-meshcentral-com-meshcentral.pdf` | https://docs.meshcentral.com/meshcentral/ | 2026-12-18 09:31 CET (création du PDF) | `4c2ec04fb40903aacf3349257bf3f27f0f97a78ed1cefc606ab4aec6eec47265` |
| `concurrents/c11-docs-meshcentral-com-meshcentral.txt` | https://docs.meshcentral.com/meshcentral/ | 2026-12-18 09:31 CET (création du PDF) | `7877cd6f45746d399fc672a2eeb831b3a4566f62ad124e0e316c726d39f162fa` |
| `concurrents/c12-docs-meshcentral-com-meshcentral-agents.pdf` | https://docs.meshcentral.com/meshcentral/agents/ | 2026-12-18 09:31 CET (création du PDF) | `699acb1123b20862c38e9d625d8fd1d7198b45dad47123d215e8dcc649676af7` |
| `concurrents/c12-docs-meshcentral-com-meshcentral-agents.txt` | https://docs.meshcentral.com/meshcentral/agents/ | 2026-12-18 09:31 CET (création du PDF) | `e817a6ee43a182aef6ca9ac17abeaf522a58457e72c52371ead4c0a61ee5f3da` |
| `concurrents/c13-docs-meshcentral-com-messaging.pdf` | https://docs.meshcentral.com/messaging/ | 2026-12-18 09:31 CET (création du PDF) | `b88817f9e04b7798e69b2ebdfb57fb8e5ad1a61ddc6235ae2d3ab296a41ed8c6` |
| `concurrents/c13-docs-meshcentral-com-messaging.txt` | https://docs.meshcentral.com/messaging/ | 2026-12-18 09:31 CET (création du PDF) | `b97ef08d51eb90f9cc5e464365091c12306bb39b3402b8d26defee35f2ad6f8f` |
| `concurrents/c14-rustdesk-com-pricing.pdf` | https://rustdesk.com/pricing | 2026-12-18 09:34 CET (création du PDF) | `bf206acc257c765d4a0e959a65b1a722bd545c926b7f504fdc2344a9a9a1a312` |
| `concurrents/c14-rustdesk-com-pricing.txt` | https://rustdesk.com/pricing | 2026-12-18 09:34 CET (création du PDF) | `37152af2dff138b6fb4b528b5cb9a909832431fee58e13a1aaced826d7bb41c3` |
| `concurrents/c15-rustdesk-com-docs-en-self-host.pdf` | https://rustdesk.com/docs/en/self-host/ | 2026-12-18 09:31 CET (création du PDF) | `e3f6bb9f8aaa38c68621497484ca6bb64e39581b1f37f16adf6ca1f9ac990556` |
| `concurrents/c15-rustdesk-com-docs-en-self-host.txt` | https://rustdesk.com/docs/en/self-host/ | 2026-12-18 09:31 CET (création du PDF) | `15b4d6f6d910112b0e59ddb5c4d9a724735890ebcc460c0223ba4098effca047` |
| `concurrents/c16-rustdesk-com-docs-en-client.pdf` | https://rustdesk.com/docs/en/client/ | 2026-12-18 09:31 CET (création du PDF) | `6f5997787f3d2786ca0948c47463481f95aa3888165e53aeb768e6e6e7b51bba` |
| `concurrents/c16-rustdesk-com-docs-en-client.txt` | https://rustdesk.com/docs/en/client/ | 2026-12-18 09:31 CET (création du PDF) | `2ef6f74e78e41d0aeff9fa2a300e6281423dc5228b17bf004add204e78caacba` |
| `concurrents/c17-github-com-rustdesk-rustdesk.pdf` | https://github.com/rustdesk/rustdesk | 2026-12-18 09:31 CET (création du PDF) | `4f35124e76fb6b96ebaf9c501e7ca548ee4405cdf11d48e734e2b34dc714cb5a` |
| `concurrents/c17-github-com-rustdesk-rustdesk.txt` | https://github.com/rustdesk/rustdesk | 2026-12-18 09:31 CET (création du PDF) | `e79d81068cc62af9778262953495437f0617d27de005644d92b79dc8e7630de4` |
| `concurrents/c18-github-com-rustdesk-rustdesk-server.pdf` | https://github.com/rustdesk/rustdesk-server | 2026-12-18 09:31 CET (création du PDF) | `d69292bf7743ffca7409b7fe6ecdc42b4d4a32722385307a3cf02cd35b3c55c9` |
| `concurrents/c18-github-com-rustdesk-rustdesk-server.txt` | https://github.com/rustdesk/rustdesk-server | 2026-12-18 09:31 CET (création du PDF) | `acd78054ae85499c678754538484b1e2fa9b3a2797a2e626f880fd8c5908847c` |
| `concurrents/c19-ninjaone-com-rmm.pdf` | https://www.ninjaone.com/rmm/ | 2026-12-18 09:31 CET (création du PDF) | `aa73761e6dba9811e1dc554dbd80168d2f6ad48c558357bcce1ef6564a110fad` |
| `concurrents/c19-ninjaone-com-rmm.txt` | https://www.ninjaone.com/rmm/ | 2026-12-18 09:31 CET (création du PDF) | `9647721413862031a0b4c25ebab911df586d0cfb10d269a3bddcbbb6f295f9c0` |
| `concurrents/c20-ninjaone-com-pricing.pdf` | https://www.ninjaone.com/pricing/ | 2026-12-18 09:31 CET (création du PDF) | `74b6ce529dc8c6783332b6a2334672ae79b68579aa3178f36924236d33753917` |
| `concurrents/c20-ninjaone-com-pricing.txt` | https://www.ninjaone.com/pricing/ | 2026-12-18 09:31 CET (création du PDF) | `20e0de850e80bf4cc00e03e5b68dae726bc45b5661086ea709849ebde797b647` |
| `concurrents/c21-ninjaone-com-msp.pdf` | https://www.ninjaone.com/msp/ | 2026-12-18 09:31 CET (création du PDF) | `5c3a1ba6482f5694ad6c46f2395be202810040efbe29133a4ae094fc11d45f11` |
| `concurrents/c21-ninjaone-com-msp.txt` | https://www.ninjaone.com/msp/ | 2026-12-18 09:31 CET (création du PDF) | `825d0753ef430d74851a07e38ba08edc1275ffd46928f55146059be3cffcd803` |
| `concurrents/c22-ninjaone-com-software-deployment.pdf` | https://www.ninjaone.com/software-deployment/ | 2026-12-18 09:31 CET (création du PDF) | `7447e13ae1c969b49934adb9632773f59e6a664e8aba2c2d592a7e308a2b29ef` |
| `concurrents/c22-ninjaone-com-software-deployment.txt` | https://www.ninjaone.com/software-deployment/ | 2026-12-18 09:31 CET (création du PDF) | `482c43b9ba025f925c6833108381bbb8a9e672c41f7993b46b1babc128bbd093` |
| `concurrents/c23-ninjaone-com-patch-management.pdf` | https://www.ninjaone.com/patch-management/ | 2026-12-18 09:31 CET (création du PDF) | `0415f6c13c8e69653c83041d76279e3392e5f7a1084d57466e8aca567ffadbb2` |
| `concurrents/c23-ninjaone-com-patch-management.txt` | https://www.ninjaone.com/patch-management/ | 2026-12-18 09:31 CET (création du PDF) | `aa6da477e77f2e8f6ead744cfc1c15ebdf7ef045ab7d140de2440e8a4e45e7cb` |
| `concurrents/c24-ninjaone-com-mdm.pdf` | https://www.ninjaone.com/mdm/ | 2026-12-18 09:31 CET (création du PDF) | `6b1ed8bc638568b0232b1345c96c6f31c92ed646d8ac3ba822fd755b2057101d` |
| `concurrents/c24-ninjaone-com-mdm.txt` | https://www.ninjaone.com/mdm/ | 2026-12-18 09:31 CET (création du PDF) | `5825e877167f141ab929249db217ab58bacb16814956e37abe444bbd0fb7c075` |
| `concurrents/c25-ninjaone-com-docs-ticketing-katana-ai-getting-started-with-the-model-c.pdf` | https://www.ninjaone.com/docs/ticketing/katana-ai-getting-started-with-the-model-context-protocol/ | 2026-12-18 09:31 CET (création du PDF) | `15cdf4469eb8a568774678b736a1a3b5d503617608be82b390a0feeea645b1c4` |
| `concurrents/c25-ninjaone-com-docs-ticketing-katana-ai-getting-started-with-the-model-c.txt` | https://www.ninjaone.com/docs/ticketing/katana-ai-getting-started-with-the-model-context-protocol/ | 2026-12-18 09:31 CET (création du PDF) | `e5b4c6beda6608c3df844bee8dde6709b2c231e2f54f9f4386acf168c3ea742d` |

## Méthode et limites

- `PREUVES-LIGNE-A-LIGNE.md` cite pour chaque affirmation l'extrait exact de la source ; l'INDEX regroupe la revue manuelle des phrases particulières.
- Les PDF sont des impressions de page, pas des captures d'écran pixel par pixel ni des archives signées par un tiers. Une archive horodatée par un tiers (Wayback Machine ou huissier) reste à faire si Maître Moussa l'exige.
- La page https://rustdesk.com/pricing est capturée en anglais (les citations du texte sont en anglais) ; la page TeamViewer tarifs est celle en français citée dans le texte.
- Les pages PALMI sont celles de la production au 18/12/2026, donc de la version 0.17.x, alors que les comparatifs citent la version 0.16.0 (voir « Écarts »).

## Écarts et affirmations à traiter

1. **Atera : comparatif reporté** (décision de Killian, confirmée le 18/12/2026). Pages, index, sitemap, llms et lignes de l'INDEX retirés ; le relevé manuel reste dans `atera/` pour plus tard.
2. **MeshCentral, ligne Multi-clients : « Domaines (Domains) »** : le terme anglais de la documentation est conservé entre parenthèses ; lien direct vers la section `#domains` (FR et EN).
3. **Version des agents** : les pages citent la version publique (0.17.0 le 18/12/2026), suivie automatiquement ; preuves `agents/v0.17.0-*`.
4. **Points PALMI à trancher** : voir ci-dessus.
5. **Captures de console de démo** : non réalisées. Les fonctions sont étayées par les pages publiques du site (texte), pas par des captures de la console ; à produire sur une instance de démo si Maître Moussa les veut.
6. **Extraits** : recopiés mot pour mot par ligne et par langue (`PREUVES-LIGNE-A-LIGNE.md`), puis contrôlés par recherche de sous-chaîne dans le texte extrait des captures (0 rejet). La relecture doit demander les originaux pour les passages qu'elle souhaite vérifier à l'œil.

## Taille

L'essentiel du poids du dossier vient des PDF des pages PALMI et de ses versions.
