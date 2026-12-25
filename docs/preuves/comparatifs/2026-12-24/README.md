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
