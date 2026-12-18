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
| `concurrents/` | Pages citées comme sources dans les 10 pages (Tactical RMM, TeamViewer, MeshCentral, RustDesk, NinjaOne) | pages capturées : PDF + texte extrait |
| `palmi-en/` | Captures du 18/12/2026 des 20 pages anglaises `/en/` de palmi-project.org (PDF + texte), pour rapprocher la colonne PALMI anglaise de sources anglaises (INDEX §3 bis) | 40 fichiers |
| `palmi/` | Pages du site public https://palmi-project.org/ qui portent les fonctions et conditions PALMI citées | 21 pages (dont la page anglaise /en/features/ai-agents/) : PDF + texte extrait |
| `agents/` | Pages de release publique des agents 0.16.0 (Sève), une par canal (Windows x64/arm64, Linux .deb/.rpm, x86_64, aarch64, macOS, Android) | 7 pages : PDF + texte extrait |

Chaque `.pdf` est l'impression de la page rendue par Google Chrome sans interface le 18/12/2026 entre 08:31 et 08:40 UTC ; le `.txt` est le texte de la même page, sur lequel portent les contrôles. Les empreintes SHA-256 se recalculent avec `shasum -a 256`.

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
6. **Extraits** : recopiés mot pour mot par ligne et par langue (`PREUVES-LIGNE-A-LIGNE.md`), puis contrôlés par recherche de sous-chaîne dans le texte extrait des captures (0 rejet). La relecture doit lire les PDF pour les passages qu'elle souhaite vérifier à l'œil.

## Taille

Le dossier pèse environ 54 Mo (dont 44 Mo de PDF) (MeshCentral 11 Mo, TeamViewer EULA 4 Mo). Aucun outil de compression n'était disponible sur le poste ; à compresser ou à sortir du dépôt si la taille gêne.
