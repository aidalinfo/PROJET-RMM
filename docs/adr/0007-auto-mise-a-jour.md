# ADR 0007 — Auto-mise à jour de l'agent avec retour arrière

- **Statut** : accepté (côté agent) ; recette Windows réelle à jouer (voir « Ce qui reste à prouver »)
- **Date** : 2026-11-27
- **Exigences** : CDC §4.3 mécanisme 7, §7.1 S6, annexe C.5. Lot 8 (signature) reporté : agents non
  signés, point d'accroche désactivé.

## Question

Un agent doit pouvoir être remplacé à distance par une nouvelle version, et **revenir seul à l'ancienne**
si la nouvelle ne se reconnecte pas. « Un agent qui ne sait pas revenir en arrière est une panne de parc
en puissance » (C.5). Comment garantir ce retour **sans dépendre du nouveau binaire** (s'il plante au
démarrage, il ne fera rien), sur Windows (service SCM), Linux (systemd) et macOS (launchd), y compris
après une coupure de courant à n'importe quel moment ?

## Options

1. **Garde-fou détaché.** L'ancien agent copie son binaire, lance cette copie en processus détaché
   (« garde »), puis s'arrête ; la garde remplace le binaire, redémarre le service, attend un témoin
   écrit par le nouvel agent et remet l'ancien sinon.
   - Le processus doit **survivre à l'arrêt du service** : sous systemd, `KillMode=control-group` tue
     tout le groupe de contrôle (il faudrait `systemd-run` et une unité transitoire) ; sous launchd, le
     groupe de processus est tué sans `AbandonProcessGroup` ; sous Windows, il faut sortir de tout objet
     de travail. Rien de cela ne se vérifie sous Linux en CI.
   - **Coupure de courant pendant l'essai** : la garde meurt avec la machine ; au redémarrage, le
     service démarre le **nouveau** binaire. S'il plante en boucle, plus personne ne revient en arrière.
     Il faudrait un second mécanisme persistant (action de récupération du SCM, `OnFailure=` systemd…).
2. **Bascule immédiate et retour par le nouveau binaire** (il se surveille lui-même) : refusé, il
   dépend exactement de ce qui peut être cassé.
3. **Période d'essai sous la surveillance de l'ancien agent (retenu).** L'ancien agent garde le service
   et le chemin de démarrage ; il lance le candidat **comme processus enfant**, avec la même
   configuration. Le candidat écrit un témoin après sa première poignée de main réussie. Rien ne change
   sur le disque tant que ce témoin n'est pas là ; ensuite seulement, bascule atomique et redémarrage.

## Décision

Option 3, avec un journal écrit avant chaque étape et relu par **tout** binaire qui démarre.

### Déroulé

| Étape | Qui | Ce qui se passe | Journal (`update.json`, répertoire d'état) |
|---|---|---|---|
| 1 | ancien | Contrôles avant tout octet : version lisible (`[0-9A-Za-z.+-_]`, 64 car. max), différente de la version courante, taille 1 o – 512 Mio, aucune mise à jour en cours. Sinon `Rejected` (ou erreur `Busy`). | — |
| 2 | ancien | `Downloading` ; téléchargement épinglé (dépôt `/packages/…` du lot 5, même certificat que le canal de contrôle), reprise par `Range`, taille plafonnée, SHA-256 calculé au fil de l'eau. Écart de taille ou d'empreinte : `Rejected`, candidat supprimé. Erreur réseau ou disque : `AgentMessage::Error`. | — |
| 3 | ancien | Point d'accroche de signature (`SignaturePolicy::Disabled` : signature ignorée et journalisée). Journal, puis `Verified`. La file d'envoi est vidée sur la connexion avant de la fermer. | `staged` |
| 4 | ancien | Session close. Candidat lancé en enfant : `<candidat> run --config <même fichier>`, variable `RMM_AGENT_PROBATION_MARKER=<état>/update-connected`. Unix : propre groupe de processus ; Windows : objet de travail à fermeture fatale. Le candidat se connecte au serveur avec **la même identité** (la passerelle remplace la session précédente, `server-gateway/src/hub.rs`) et refuse toute mise à jour. | `staged` |
| 5a | ancien | Témoin = version attendue → candidat arrêté (SIGTERM au groupe, puis SIGKILL après 5 s ; objet de travail terminé sous Windows), journal, **bascule**, redémarrage sur le nouveau binaire. | `committed` |
| 5b | ancien | Candidat arrêté avant le témoin (plantage : échec immédiat), ou délai `rollback_after_secs` dépassé (borné à 30 s – 1 h) → candidat tué, supprimé, journal effacé ; l'ancien se reconnecte et rapporte `RolledBack { failed_version, reason }`. | — |
| 6 | nouveau | Démarré par le gestionnaire de services : `boots += 1`. Première poignée de main dans le délai → confirmation (ancien binaire supprimé, journal effacé). Délai dépassé, ou plus de 3 démarrages sans connexion → ancien binaire remis, redémarrage. | `committed` → — |
| 7 | ancien | Redémarré après un retour arrière : lit `committed` alors que sa version n'est pas la version cible → nettoie, rapporte `RolledBack`. | — |

### Bascule : une seule opération atomique par OS

- **Linux, macOS** : candidat déposé à côté du binaire (`/usr/bin/rmm-agent.new`, même volume).
  Bascule : `link(rmm-agent, rmm-agent.previous)` puis `rename(rmm-agent.new, rmm-agent)` — remplacement
  atomique de l'entrée de répertoire, le processus en cours garde son image. Retour :
  `rename(rmm-agent.previous, rmm-agent)`. Redémarrage par `exec` du binaire de démarrage (même PID :
  systemd et launchd ne voient qu'un processus qui continue ; en cas d'échec de l'`exec`, sortie non
  nulle et `Restart=always` / `KeepAlive` relancent).
- **Windows** : un binaire en cours d'exécution peut être renommé mais pas remplacé ni supprimé, et deux
  renommages successifs laisseraient un instant sans `rmm-agent.exe` (coupure à ce moment = machine
  perdue). Le candidat est donc déposé sous un **nom versionné** (`C:\Program Files\rmm\rmm-agent-0.3.0.exe`)
  et la bascule **change le chemin du binaire du service** (`ChangeServiceConfigW`, une écriture du
  registre) ; le retour remet l'ancien chemin. Aucun fichier n'est renommé ; l'ancien binaire est
  supprimé après confirmation, quand il ne tourne plus. Redémarrage : le service s'arrête avec un code
  non nul, le SCM le relance (actions de récupération déjà installées : 5 s, 30 s, 60 s) sur le binaire
  qu'il désigne désormais. `uninstall --purge` supprime tous les `rmm-agent*.exe`.

### Pourquoi c'est sûr

| Cas | Ce qui se passe |
|---|---|
| **Binaire corrompu** (taille ou SHA-256) | `Rejected` avant toute bascule ; candidat supprimé ; l'ancien n'a pas été arrêté. |
| **Coupure de courant** pendant le téléchargement | Pas de journal : au démarrage, les restes (`rmm-agent.new`, binaires versionnés non désignés) sont supprimés. |
| **Coupure pendant l'essai** | Le chemin de démarrage désigne toujours l'ancien binaire. Au démarrage, journal `staged` → candidat supprimé, `RolledBack` rapporté. |
| **Coupure pendant la bascule** | Journal `committed` écrit **avant** la bascule ; chaque étape est atomique. Au démarrage, le binaire qui tourne se reconnaît par sa version : l'ancien nettoie et rapporte `RolledBack` ; le nouveau attend sa confirmation. Le test `une_coupure_de_courant_a_chaque_etape_reste_recuperable` coupe après chaque opération de fichier et vérifie que le chemin de démarrage désigne toujours un binaire complet et que le démarrage conclut. |
| **Nouvelle version qui plante au démarrage** (boucle) | Pendant l'essai : l'enfant s'arrête avant le témoin → échec immédiat, l'ancien reprend la main. Après la bascule (cas résiduel ci-dessous) : plus de 3 démarrages sans connexion → retour arrière. |
| **Nouvelle version qui démarre mais ne se connecte jamais** | Essai : délai dépassé → enfant tué (avec ses descendants), retour arrière. Après la bascule : délai dépassé → ancien binaire remis, redémarrage. |
| **Arrêt du service pendant l'essai** | Enfant arrêté ; journal `staged` laissé ; le démarrage suivant conclut au retour arrière. |
| **Mise à jour vers la même version** | **Refusée** (`Rejected`, « version déjà installée ») sans téléchargement : elle n'apporterait rien et, sous Windows, le nom versionné du candidat serait celui du binaire en cours. |
| **Deux ordres simultanés** | Le second reçoit `Busy` (corrélation `update`). |
| **Rétrogradation** (version inférieure) | **Acceptée.** C'est le levier de reprise du serveur : une version qui se connecte mais se comporte mal ne peut être corrigée qu'en repoussant la précédente. La comparaison de versions ne protège de rien sans signature (le serveur, qui peut déjà faire exécuter n'importe quoi en `SYSTEM`, est la racine de confiance) ; la publication d'une version est réservée à l'administrateur d'instance (tâche serveur). À réexaminer avec le lot 8 (anti-rejeu signé). Limite : une version antérieure à ce mécanisme n'écrit pas le témoin : l'essai échoue au délai, l'ancien reste. |

### Cas résiduel, accepté

Sous Windows, le candidat en essai tourne en mode `run` (pas sous le répartiteur du SCM) : le chemin
`service` du nouveau binaire n'est exercé qu'après la bascule. S'il démarre jusqu'à notre code, la règle
« délai ou 3 démarrages » le couvre. **S'il ne peut pas démarrer du tout comme service** (plantage avant
la lecture du journal), rien ne le remet en arrière. Ce risque est jugé faible : l'essai a déjà prouvé,
sur le poste même, configuration, clés, TLS épinglé et poignée de main avec le même compte `SYSTEM` ; le
code d'entrée du service est mince et identique d'une version à l'autre ; il est vérifié par la recette
Windows de chaque version (procédure dans `docs/exploitation/binaires-agent.md`). Sous Unix, le binaire
est lancé de la même façon en essai et en service (`run`), ce résidu n'existe pas.

## Test réel

- **Sous Linux, en CI** (`seve test`) :
  - machine à états sur un vrai système de fichiers temporaire, faux candidat et horloge figée de tokio
    (`crates/agent/src/update/tests.rs`, `probation.rs`) : essai réussi puis confirmation, essai raté
    (muet ou plantage), délai exact, candidat sourd à l'arrêt tué, arrêt de l'agent pendant l'essai,
    nouveau binaire qui ne se connecte pas après la bascule, boucle de plantages, **coupure de courant
    après chaque opération de fichier** ;
  - lanceur Unix réel : le témoin est écrit par l'enfant, l'arrêt atteint ses petits-enfants ;
  - de bout en bout contre le faux serveur (`crates/agent/tests/update.rs`) : ordre reçu, téléchargement
    épinglé, binaire corrompu refusé (`Rejected`, ancien intact), même version refusée, candidat (script)
    qui se connecte → bascule et redémarrage demandé, candidat qui plante → `RolledBack` rapporté après
    reconnexion, confirmation du nouvel agent, boucle → retour et rapport par l'ancien ;
  - bascule Windows par le chemin du service (registre simulé) et nettoyage des binaires versionnés
    (`crates/agent-windows/src/update/mod.rs`), compilés aussi pour les deux cibles MSVC.
- **Windows réel** : construction des `.exe` par `agent-windows.yml` (vérification de compilation de
  `agent-windows-host`). La recette sur VM (procédure dans `docs/exploitation/binaires-agent.md`) reste
  à jouer : publication d'une version N+1, mise à jour, provocation d'un retour arrière.

## Côté serveur

Publication des versions (catalogue de l'instance, `rmm.agent_releases`, réservé à l'administrateur de
l'instance), campagnes par organisation (`rmm.agent_update_campaigns`, `rmm.agent_update_targets`,
couvertes par C3), déploiement progressif par le planificateur (`crates/server-tasks/src/campaigns.rs` :
au plus `batch_size` machines en vol, arrêt automatique quand `échecs × 100 > seuil × max(terminées,
min(lot, tentées))`), binaire servi par l'écouteur agents (`/packages/agent/{campagne}/{machine}/{jeton}`,
jeton lié à la cible). L'état rapporté par l'agent est enregistré par la passerelle **avant** sa
diffusion, sur la **seule tentative la plus récente** de la machine vers cette version (l'historique
d'une campagne passée n'est jamais réécrit) ; le succès est la reconnexion en version cible.

Bornes (revue de sécurité, migration `0008`) : chaque campagne a une **échéance** (`deadline_at`,
7 jours par défaut, de 1 heure à 90 jours) au-delà de laquelle ses machines non terminées sont closes et
elle passe `expired` ; le **retrait** d'une version est toujours possible (retrait d'urgence, portée de
l'instance) : il clôt les machines qui attendent ou reçoivent ce binaire dans toutes les organisations,
et le dépôt refuse dès lors de le servir. Test de bout en bout :
`crates/server/tests/agent_update_e2e.rs` (succès, binaire altéré refusé, retour arrière rapporté et
campagne arrêtée).

## Ce qui reste à prouver

- Sur Windows réel : que la relance du SCM par les actions de récupération prend bien en compte le
  nouveau chemin du binaire, et que l'objet de travail emporte l'assistant de bureau d'un candidat.
  Procédure : `docs/exploitation/binaires-agent.md` §6.
