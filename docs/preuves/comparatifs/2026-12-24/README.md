# Preuves des comparatifs : corrections du 24/12/2026 (issue #388)

Complète les dossiers du 18/12 et du 19/12. Les lignes de preuve restent dans
`../2026-12-18/PREUVES-LIGNE-A-LIGNE.md` ; les lignes modifiées le 24/12 renvoient ici. Seules les lignes
corrigées ont été relues ce jour-là : le reste des comparatifs garde sa date du 19/12/2026.

## Captures

Un fichier court par page officielle relevée le 24/12/2026 : adresse, date du relevé, empreinte SHA-256 de
l'original et seulement les passages cités. **Aucune copie complète ne va dans le dépôt** : les originaux sont
conservés à part. L'empreinte du tableau est celle de l'original, pas celle du fichier court.
`tools/comparatifs/grille-preuves.mjs` lit l'adresse et la date de chaque fichier dans ce tableau.

| Fichier | Source | Capture | SHA-256 |
|---|---|---|---|
| `concurrents/c27-rustdesk-com-advanced-settings.txt` | https://rustdesk.com/docs/en/self-host/client-configuration/advanced-settings/ | 2026-12-24 | `aa7d88486ca131f054047ed8b4af779e7b4225026550f7fdfe5736c605d05afd` |
| `concurrents/c28-github-com-amidaware-tacticalrmm-releases.txt` | https://github.com/amidaware/tacticalrmm/releases | 2026-12-24 | `599f15624acf1842cdcd4157354bcfe8c28f98e145386ade02aac7422e9c3643` |
| `concurrents/c29-docs-tacticalrmm-com-maintenance-mode.txt` | https://docs.tacticalrmm.com/functions/maintenance_mode/ | 2026-12-24 | `a92586d59d458ebb05aeb650f3e4b3ed6cff683fce4e37c163f6339f5fe47e43` |
| `concurrents/c30-docs-meshcentral-com-devicetabs.txt` | https://docs.meshcentral.com/meshcentral/devicetabs/ | 2026-12-24 | `48dfbd899f98b96be40597994dc27feaa549b44d775e48c8c2883e2537fea12d` |
| `concurrents/c31-docs-meshcentral-com-meshctrl.txt` | https://docs.meshcentral.com/meshctrl/ | 2026-12-24 | `26ca7bfe7894a30a38e0de8f6b33d9d881945f29cd7d8f957bd4095f7b9b6d57` |
| `concurrents/c32-teamviewer-com-asset-patch-management.txt` | https://www.teamviewer.com/en/platform/one/features/asset-patch-management/ | 2026-12-24 | `07637286c6921cccebada0b4b282e47dab4ad159ad9dc84973b29c523518ef60` |
| `concurrents/c33-ninjaone-com-mcp.txt` | https://www.ninjaone.com/docs/ticketing/katana-ai-getting-started-with-the-model-context-protocol/ | 2026-12-24 20:32 CET | `84a87551b03af67252ab8c48dc662c8050654bec92ee037f837526414fa72003` |
| `concurrents/c34-ninjaone-com-remote-file-browser.txt` | https://www.ninjaone.com/docs/remote-and-quick-connect/remote-troubleshooting/remote-file-browser/ | 2026-12-24 20:32 CET | `4ab65354c9d97854077bea5b98390643bba008034f70762a0ea6ba725272f5b1` |
| `concurrents/c35-ninjaone-com-device-details.txt` | https://www.ninjaone.com/docs/endpoint-management/device-details/ | 2026-12-24 20:32 CET | `46098003b1754539b6387bcf9a207bb7164ad2d89253fe03e305111326657d78` |
| `concurrents/c36-ninjaone-com-audit-logging.txt` | https://www.ninjaone.com/endpoint-management/audit-logging/ | 2026-12-24 20:32 CET | `6ae0069d8f49f90b493e913a99f39cd3926b1f7dd60dfe8f12e203a56bcfffe5` |
| `concurrents/c37-ninjaone-com-maintenance-mode.txt` | https://www.ninjaone.com/docs/endpoint-management/maintenance-mode/ | 2026-12-24 20:32 CET | `16947291401add2a5b201caae28554b5d81b2ab03b1af2048cad7fcc4b2581e0` |
| `concurrents/c38-ninjaone-com-os-patch-guide.txt` | https://www.ninjaone.com/docs/patch-management/os-patch-guide/ | 2026-12-24 20:32 CET | `e0623c55a2e2503d1686d11abe2a6474eed15d52c28af9ba6edef143a5b47de9` |
| `concurrents/c39-trustpage-ninjaone-com-subprocessors.txt` | https://trustpage.ninjaone.com/subprocessors/ | 2026-12-24 20:32 CET | `966049063506ff2462e56d253bd718fa33fa94385f44fcf74930bae70be0a98e` |
| `concurrents/c40-ninjaone-com-backup-faq.txt` | https://www.ninjaone.com/docs/backup/ninjaone-backup-faq/ | 2026-12-24 20:32 CET | `bd49fe7ba19c2e458793956300bc9aaea53f51e61a4dfc44dbbad07d14aeb475` |
| `concurrents/c41-ninjaone-com-msp.txt` | https://www.ninjaone.com/msp/ | 2026-12-24 20:32 CET | `86df5f25df28affca6cfdc6440dbc1aa959ae2a8558e54d6a0c45a801d2f94a0` |

## Ce qui a changé

- Grille : RustDesk (terminal), Tactical RMM (journal d'audit ; précision sur les fenêtres de maintenance),
  MeshCentral (journal d'audit, scripts), TeamViewer (correctifs, déploiement), NinjaOne (agents IA, transfert
  de fichiers, journaux Windows, journal d'audit, fenêtres de maintenance, hébergement en France).
- Second tableau : « IA / MCP » et « Mode de fourniture » (NinjaOne), « Déploiement de logiciels » (TeamViewer).
- La mention NinjaOne d'un serveur MCP limité à la supervision est retirée : la page ne l'écrit plus. La capture
  du 18/12 reste dans son dossier.

Limites : relevés sans horodatage par un tiers, fonctions non testées, non relus par un juriste.

## Comparatifs Medulla, NetLock RMM et Breeze (#387)

Un fichier court par page relevée le 24/12/2026 : adresse (celle que la page comparative cite pour ce produit), date,
empreinte SHA-256 de l'original et seulement les passages cités. Les originaux sont conservés à part.

| Fichier | Adresse | Date | SHA-256 |
|---|---|---|---|
| `concurrents/c42-medulla-f-inventaire.txt` | https://medulla-tech.io/solution-rmm/inventaire/ | 24/12/2026 | 7725c5c73d5b89eaac3fe5fb792cd8ad56dc898d50fd6e312a0cd025003325bc |
| `concurrents/c43-medulla-f-supervision-informatique.txt` | https://medulla-tech.io/solution-rmm/supervision-informatique/ | 24/12/2026 | 4aefebd7b1dd09de12dc81b8074ca827a4c92b546001777a66df78f296107cbf |
| `concurrents/c44-medulla-d-pmad.txt` | https://docs.medulla-tech.io/books/medulla-guide-dutilisation-pas-a-pas/page/prise-en-main-a-distance | 24/12/2026 | 98b93fdbd08187bd19756ff1832a2dd1c33ae0f8bbe7de2e8d48278a1de0dd24 |
| `concurrents/c45-medulla-d-xmpp.txt` | https://docs.medulla-tech.io/books/medulla-guide-dutilisation-pas-a-pas/page/console-xmpp | 24/12/2026 | c2dcaa7fda9307ad182c1ff30fee8bd017813e3a5367206f104567044c7563e8 |
| `concurrents/c46-medulla-d-act.txt` | https://docs.medulla-tech.io/books/medulla-guide-dutilisation-pas-a-pas/page/action-rapide-personnalisee | 24/12/2026 | 2b5c76f72e4b2e9517926369152b16d184b703e1981669ee56ff8859d09dc93b |
| `concurrents/c47-medulla-f-deploiement-logiciel.txt` | https://medulla-tech.io/solution-rmm/deploiement-logiciel/ | 24/12/2026 | f65ac56f132cb6f443feb4fa0f373e6964022b07178cb48447d1f9f34cb56546 |
| `concurrents/c48-medulla-f-gestion-mises-a-jour.txt` | https://medulla-tech.io/solution-rmm/gestion-mises-a-jour/ | 24/12/2026 | 2f90c79ce395cebce1a26e41a6af57002d45e54eb7af0d0d97c81bce966cc4ef |
| `concurrents/c49-medulla-changelog-5-6-6.txt` | https://github.com/medulla-tech/medulla/releases/tag/5.6.6 | 24/12/2026 | c26914af04a7d940ad9571d6e485a392df77fe0a505948cd2f1fbaa300176e00 |
| `concurrents/c50-medulla-saas.txt` | https://medulla-tech.io/saas/ | 24/12/2026 | c30cbc336c57c0c8d4a415ac2a99154758b1dd625d027874e70dff44c690fb53 |
| `concurrents/c51-medulla-f-module-mdm.txt` (aucun passage cité, pas de fichier) | https://medulla-tech.io/solution-rmm/module-mdm/ | 24/12/2026 | 7042f185094226077b7935a87ea2e8e077f063da11973ff96681248d1b341545 |
| `concurrents/c52-medulla-msp.txt` | https://medulla-tech.io/industrie/services-it-esn-msp/ | 24/12/2026 | 9763a87541ef44e3a148e79651572b33f2625dd0a2a3abf14e931a8373b75aa9 |
| `concurrents/c53-medulla-f-audits-et-reporting.txt` | https://medulla-tech.io/solution-rmm/audits-et-reporting/ | 24/12/2026 | 798b06acd2952c8de47b97327694603055d78d039a181313ce64f59407a20f85 |
| `concurrents/c54-medulla-sc.txt` | https://medulla-tech.io/script-medulla/ | 24/12/2026 | 6e0dcd33dad2a7f991b3993f3f3e931705d0ca0a0f762c426bb1ba0f34d43120 |
| `concurrents/c55-netlock-readme.txt` | https://github.com/0x101-Cyber-Security/NetLock-RMM | 24/12/2026 | 4d2af9421df1300ff09aaed22a41dfbac0cc5ada3fb0b0873332322222f13b18 |
| `concurrents/c56-netlock-f-monitoring.txt` | https://netlockrmm.com/features/monitoring | 24/12/2026 | fa589cce3532697f984ae6a2e85197063af9a8d1b7290dfd1af122894db200d7 |
| `concurrents/c57-netlock-changelog.txt` | https://netlockrmm.com/changelog | 24/12/2026 | 957d013330a509a8acf1d600760466d8a961f28aa37c580f2c6bba8af2b411b1 |
| `concurrents/c58-netlock-f-mdm.txt` | https://netlockrmm.com/features/mdm | 24/12/2026 | c46c8276e90682f9252cc4038f3aa5847514356424fbf073c29cc1d5b5548bb7 |
| `concurrents/c59-netlock-f-remote-access.txt` | https://netlockrmm.com/features/remote-access | 24/12/2026 | 41c0953da3af65f97f839393b8b88246b46f571817129f879e66d08cd48c149a |
| `concurrents/c60-netlock-f-automation.txt` | https://netlockrmm.com/features/automation | 24/12/2026 | 338af5db088f1e77eff957a1259855a3f653c284c62f2db795d52596ff7f3205 |
| `concurrents/c61-netlock-f-software-deployment.txt` | https://netlockrmm.com/features/software-deployment | 24/12/2026 | ac5557df3d81d1acb519b26f2917928126c645db7d60e82c4d326103dc68cff9 |
| `concurrents/c62-netlock-f-patch-management.txt` | https://netlockrmm.com/features/patch-management | 24/12/2026 | ed0aaad17363a03f123f2ef0285b2e98df29a17e5e54fabbb70b1e10db0f0682 |
| `concurrents/c63-netlock-f-ticketing.txt` | https://netlockrmm.com/features/ticketing | 24/12/2026 | 62cecc114015176d18307ab3131b4dae7dcf64b6d9fd7a9d839135f404b2a57f |
| `concurrents/c64-netlock-f-multi-tenancy.txt` | https://netlockrmm.com/features/multi-tenancy | 24/12/2026 | 92bdefedd3a2257f3a17fab11b522d18b7fbe30960e4ecceeecd5ec7c2a11dbf |
| `concurrents/c65-netlock-f-auditing.txt` | https://netlockrmm.com/features/auditing | 24/12/2026 | d53496d146b6f271b5455851467e8e71054e5fabbea2ef6efcc0d110f7bbcab0 |
| `concurrents/c66-netlock-pricing.txt` (aucun passage cité, pas de fichier) | https://netlockrmm.com/pricing/ | 24/12/2026 | 5fe92a9263350148f50c0a17552315be4eb74e2a6c18f3ef8764ac0a9d3ada57 |
| `concurrents/c67-breeze-swinv.txt` | https://docs.breezermm.com/features/software-inventory/ | 24/12/2026 | 6c41f7aa555c0cc6d5a6bae411074ceb47f9d0fb58df023e5443e6a821456732 |
| `concurrents/c68-breeze-mon.txt` | https://docs.breezermm.com/features/monitors/ | 24/12/2026 | 645abf4e27d1f1ecd3de62c5c4cf399c5cdc3d06a1a2ef9e4ebb573144154d37 |
| `concurrents/c69-breeze-remote.txt` | https://docs.breezermm.com/features/remote-access/ | 24/12/2026 | 5e04d7f1ee8915d44055366c511d58fdb50188f4401ee8d1409120178116f78c |
| `concurrents/c70-breeze-scripts.txt` | https://docs.breezermm.com/features/scripts/ | 24/12/2026 | 4599ca15975c4b870287fa7d1dc24d9eeebab51835bf693ca7ffb45fe9389c8c |
| `concurrents/c71-breeze-maint.txt` | https://docs.breezermm.com/features/maintenance-windows/ | 24/12/2026 | 1a8882e083b349459cab8f3ef0161e02e951ecaa90b4694b6f4288f71a433867 |
| `concurrents/c72-breeze-patch.txt` | https://docs.breezermm.com/features/patch-management/ | 24/12/2026 | f6a1f4a119a1e3fd92f074c1aff6132bcea24b7f887b3eab3a871251220764d0 |
| `concurrents/c73-breeze-vuln.txt` | https://docs.breezermm.com/features/vulnerability-management/ | 24/12/2026 | d71fe0657221f1620b9bf6aef48aececc1a1da344f1cffa528810376f2b355fa |
| `concurrents/c74-breeze-backup.txt` | https://docs.breezermm.com/backup/overview/ | 24/12/2026 | 9e0771a3973f21469b065ecbbf805d69fffc07ad2e11d4e9c884a2987f48a771 |
| `concurrents/c75-breeze-readme.txt` | https://github.com/LanternOps/breeze | 24/12/2026 | 664fc903d116859ffc8491ac8a82cb37e26a65fe66867370598eecb2b22e6458 |
| `concurrents/c76-breeze-mobile.txt` (aucun passage cité, pas de fichier) | https://docs.breezermm.com/features/mobile/ | 24/12/2026 | 7031c80ffa283dc79795145906a46e1ce32d665a3438ef30329ecf503c497bd4 |
| `concurrents/c77-breeze-partner.txt` (aucun passage cité, pas de fichier) | https://docs.breezermm.com/reference/partner-management/ | 24/12/2026 | a6ce243d5c4319c79571feb1a9dc2ec24d61a8b841cd95d716eb4ebea282439c |
| `concurrents/c78-breeze-audit.txt` | https://docs.breezermm.com/reference/audit-logs/ | 24/12/2026 | 2e985354471191e205241508e5c7c77631166af67f718c1f4de5e264e965d5c3 |
| `concurrents/c79-breeze-ai.txt` (aucun passage cité, pas de fichier) | https://docs.breezermm.com/features/ai/ | 24/12/2026 | 453afa007b394f45580d7fc1540cefb2f194070ce906ea30a038b02881bde76c |
| `concurrents/c80-breeze-mcp.txt` | https://docs.breezermm.com/features/mcp-server/ | 24/12/2026 | fe53bf463ccfbe221d43627c6993d92dc96061d9ef25f51673fa94f0b7e17ac7 |
| `concurrents/c81-breeze-eelic.txt` (aucun passage cité, pas de fichier) | https://github.com/LanternOps/breeze/blob/main/ee/LICENSE | 24/12/2026 | 7e5387946437605f5dd5b39e75f9858b7cc4491eb1a2607d46c70f39d8261347 |
| `concurrents/c82-breeze-pricing.txt` | https://breezermm.com/pricing/ | 24/12/2026 | 74de886e2b9d76b92c9cc1b61c4a522e7136bd846dfb5d85a60ed0ad5d94d45e |
| `concurrents/c83-breeze-rel.txt` (aucun passage cité, pas de fichier) | https://github.com/LanternOps/breeze/releases | 24/12/2026 | 3620ad37edd70a304a90a68df0f5ce221f32586540a35c91d824912c135948cb |
| `concurrents/c84-breeze-regional.txt` (aucun passage cité, pas de fichier) | https://docs.breezermm.com/reference/regional-settings/ | 24/12/2026 | 76927447533dd1c8a2f85ff85c43a2658154ca2b40cd69f44091c0643fd5a1a3 |
| `concurrents/c85-medulla-cgv.txt` | https://medulla-tech.io/CGV.pdf | 24/12/2026 | `bb4d32769f3513ce211dc0c5ef58b5401884b7b1b56d4ac2af5540ee3865d3de` |

CGV de Natsu (version V3 du 22/09/2026, citée pour la licence de Medulla) : https://medulla-tech.io/CGV.pdf . Le PDF n'est pas republié ici (dépôt public) ; SHA-256 du PDF relevé : bb4d32769f3513ce211dc0c5ef58b5401884b7b1b56d4ac2af5540ee3865d3de. La seule phrase citée est dans `concurrents/c85-medulla-cgv.txt`.

`palmi/` : pages du site PALMI copiées le 24/12/2026 (adresse en première ligne de chaque fichier), pour la colonne PALMI.
