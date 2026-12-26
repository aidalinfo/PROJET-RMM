# ADR 0007 — Auto-mise à jour de l'agent avec retour arrière

- **Statut** : accepté (côté agent) ; gardien vérifié sur VM Windows ARM64 (2026-11-28), recette sur
  x86_64 réelle à jouer ; défaut serveur n° 1 corrigé (« Succès côté serveur ») et vérifié sur VM
  (2026-11-28, voir « Ce qui reste à prouver »)
- **Date** : 2026-11-27 ; révisé le 2026-11-28 (gardien du retour arrière sous Windows : le cas
  résiduel est comblé ; succès côté serveur acquis seulement après la bascule)
- **Exigences** : CDC §4.3 mécanisme 7, §7.1 S6, annexe C.5. Lot 8 (signature) reporté à la
  rédaction ; vérification de la signature des mises à jour : [ADR 0044](0044-signature-detachee-des-mises-a-jour.md).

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
| 3 | ancien | Point d'accroche de signature (`SignaturePolicy::Disabled` : signature ignorée et journalisée). *Mention du 26 décembre 2026 : depuis la 0.17.25, la signature est exigée et vérifiée à l'étape 1, avant le téléchargement ([ADR 0044](0044-signature-detachee-des-mises-a-jour.md)).* Journal, puis `Verified`. La file d'envoi est vidée sur la connexion avant de la fermer. | `staged` |
| 4 | ancien | Session close. Candidat lancé en enfant : `<candidat> run --config <même fichier>`, variable `RMM_AGENT_PROBATION_MARKER=<état>/update-connected`. Unix : propre groupe de processus ; Windows : objet de travail à fermeture fatale. Le candidat se connecte au serveur avec **la même identité** (la passerelle remplace la session précédente, `server-gateway/src/hub.rs`), annonce `on_probation` dans sa poignée de main (sa version n'est pas la version installée, voir « Succès côté serveur ») et refuse toute mise à jour. | `staged` |
| 5a | ancien | Témoin = version attendue → candidat arrêté (SIGTERM au groupe, puis SIGKILL après 5 s ; objet de travail terminé sous Windows), journal, **bascule**, redémarrage sur le nouveau binaire. | `committed` |
| 5b | ancien | Candidat arrêté avant le témoin (plantage : échec immédiat), ou délai `rollback_after_secs` dépassé (borné à 30 s – 1 h) → candidat tué, supprimé, journal effacé ; l'ancien se reconnecte et rapporte `RolledBack { failed_version, reason }`. | — |
| 5a′ | ancien (Windows) | Avant la bascule : gardien du retour arrière enregistré (service `rmm-agent-recovery`, binaire = l'ancien, `recover`) ; bascule ; gardien démarré. | `committed` |
| 6 | nouveau | Démarré par le gestionnaire de services : `boots += 1`. Première poignée de main dans le délai → confirmation (gardien désenregistré, ancien binaire supprimé, journal effacé). Délai dépassé, ou plus de 3 démarrages sans connexion → ancien binaire remis, redémarrage. | `committed` → — |
| 6′ | gardien (Windows) | Le nouveau binaire ne donne aucun signe de vie (`boots` n'avance plus) pendant le délai + 120 s → ancien binaire remis, processus du nouveau terminés, service relancé ; puis il se désenregistre. | `committed` |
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
| **Nouvelle version qui plante au démarrage** (boucle) | Pendant l'essai : l'enfant s'arrête avant le témoin → échec immédiat, l'ancien reprend la main. Après la bascule : plus de 3 démarrages sans connexion → retour arrière ; sous Windows, plantage **avant** notre code (avant `StartServiceCtrlDispatcher`) → gardien, ci-dessous. |
| **Nouvelle version qui ne démarre jamais sous le SCM** (Windows : pas d'appel à `StartServiceCtrlDispatcher` en 30 s, erreur 1053) | Gardien : aucun signe de vie dans le délai + 120 s → ancien binaire remis, processus figé terminé, service relancé. |
| **Nouvelle version qui démarre mais ne se connecte jamais** | Essai : délai dépassé → enfant tué (avec ses descendants), retour arrière. Après la bascule : délai dépassé → ancien binaire remis, redémarrage. |
| **Arrêt du service pendant l'essai** | Enfant arrêté ; journal `staged` laissé ; le démarrage suivant conclut au retour arrière. |
| **Mise à jour vers la même version** | **Refusée** (`Rejected`, « version déjà installée ») sans téléchargement : elle n'apporterait rien et, sous Windows, le nom versionné du candidat serait celui du binaire en cours. |
| **Deux ordres simultanés** | Le second reçoit `Busy` (corrélation `update`). |
| **Rétrogradation** (version inférieure) | **Acceptée.** C'est le levier de reprise du serveur : une version qui se connecte mais se comporte mal ne peut être corrigée qu'en repoussant la précédente. La comparaison de versions ne protège de rien sans signature (le serveur, qui peut déjà faire exécuter n'importe quoi en `SYSTEM`, est la racine de confiance) ; la publication d'une version est réservée à l'administrateur d'instance (tâche serveur). À réexaminer avec le lot 8 (anti-rejeu signé). Limite : une version antérieure à ce mécanisme n'écrit pas le témoin : l'essai échoue au délai, l'ancien reste. |

### Gardien du retour arrière (Windows) — le cas résiduel est comblé

**Le trou.** Sous Windows, le candidat en essai tourne en mode `run`, pas sous le répartiteur du SCM :
le chemin `service` du nouveau binaire n'est exercé qu'après la bascule. S'il atteint notre code, la
règle « délai ou 3 démarrages » le couvre. Mais un binaire qui **plante avant**
`StartServiceCtrlDispatcher` (DLL manquante : c'était `0xC0000135` avant la CRT statique ; panique
d'initialisation), ou qui **ne l'appelle jamais** (le SCM abandonne au bout de 30 s, erreur 1053)
n'atteint jamais `reconcile` : personne ne revenait en arrière. Le CDC (S6, C.5) exige un retour
**inconditionnel** : le commanditaire a décidé de combler ce trou (2026-11-28).

**Pourquoi pas les actions de récupération du SCM seules.** La piste naturelle était
`ChangeServiceConfig2W(SERVICE_CONFIG_FAILURE_ACTIONS)` avec `SC_ACTION_RUN_COMMAND` (lancer l'ancien
binaire en `recover` sur échec répété). Mais le SCM ne met les actions de récupération en file que
lorsqu'un service **lancé** échoue : processus terminé sans avoir signalé `SERVICE_STOPPED`, ou arrêté
avec un code non nul (`SERVICE_FAILURE_ACTIONS_FLAG`) ; c'est l'événement 7031/7034 (« … s'est
arrêté de façon inattendue … action corrective »). Un **échec de démarrage** (processus qui sort ou
se fige avant de se connecter au SCM) donne les événements 7000/7009 (1053, 1067) et n'est pas traité
comme une panne d'un service en cours : les actions de récupération n'y sont pas jouées. Les deux cas
exigés seraient restés ouverts. De plus, une `SC_ACTION_RUN_COMMAND` dans la chaîne remplacerait une
relance et fausserait le compteur `MAX_BOOTS`, qui repose sur ces relances. Les actions de
récupération du service principal restent donc des **relances** (5 s, 30 s, 60 s, remise à zéro après
un jour, appliquées aussi à une sortie en erreur) ; elles sont réécrites à l'installation, à la
réinstallation et à **chaque bascule** (`set_executable`), pour qu'une configuration altérée entre-temps
ne prive pas le nouveau binaire de ses relances. Le comportement exact du SCM sur un échec de
démarrage est observé par la recette (`docs/recette/retour-arriere-scm.md`) ; la conception ne
dépend pas de lui.

**Le mécanisme : un second service, sur l'ancien binaire.** `rmm-agent-recovery` (`LocalSystem`,
démarrage automatique, relances sur échec), binaire `"<ancien binaire>" recover` :

1. **Armement**, par l'ancien agent, dans la bascule (`ImageSwitch::commit`), après l'écriture du
   journal `committed` : **tout gardien resté d'une mise à jour précédente désarmé** (arrêt effectif
   puis disparition du SCM attendus, 30 s au plus chacun : `clear_recovery`) → gardien **créé**
   → chemin du service principal changé → gardien démarré. Un échec à une étape défait les
   précédentes et la bascule est refusée (l'ancien reste, `Rejected`). Une coupure entre deux étapes
   est sans danger : le gardien enregistré démarre avec la machine et constate que l'ancien binaire
   est encore désigné.

   **Jamais de bascule sans un gardien armé pour elle** (correctif du 2026-11-28, après revue). Le
   désarmement de la confirmation précédente est au mieux (`finalize` ne fait pas échouer la
   confirmation) : un gardien qui ne s'arrête pas dans le délai — il exécute `restart` ou
   `ensure_running`, appels bloquants (30 à 90 s) qui n'observent pas la demande d'arrêt — reste
   enregistré, voire vivant. Avant le correctif, la mise à jour suivante le **reconfigurait** en
   place (`ChangeServiceConfigW`, effectif au prochain démarrage seulement) et prenait
   `ERROR_SERVICE_ALREADY_RUNNING` pour un succès : le processus resté, avec son ancien état, passait
   pour le nouveau gardien. Pire, à sa première issue définitive (`Finished`, `LeftAlone`,
   `AlreadyRestored` s'il observait le journal entre l'écriture de `committed` et le changement du
   chemin), il appelait `forget_recovery`, qui supprimait le service par son nom : la bascule partait
   sans gardien. (La chaîne exacte de la revue — gardien périmé qui juge le nouveau journal
   incohérent — ne se produit pas : `accepts` ne lie pas `previous` au binaire en cours, le gardien
   périmé accepte le journal suivant ; les autres issues suffisent à créer le trou.) Désormais :
   - le désarmement préalable est **strict** : délai d'arrêt ou de disparition dépassé → la bascule
     est refusée proprement ;
   - le gardien est **créé**, jamais reconfiguré : un service encore présent (ou marqué pour
     suppression) est une erreur ;
   - `ERROR_SERVICE_ALREADY_RUNNING` au démarrage du gardien est une **erreur**
     (`RecoveryAlreadyRunning`) : chemin du service remis, gardien désarmé, bascule refusée.
2. **Indépendance.** Le gardien est un processus du SCM, pas un enfant : il survit à l'arrêt du
   service principal ; en démarrage automatique, il reprend après une coupure. Il ne dépend en rien
   du nouveau binaire. Il tourne depuis l'ancien binaire, qui reste donc sur le disque tant qu'il
   existe.
3. **Règle de décision** (`crates/agent/src/update/guard.rs`, testée sous Linux) : un « homme mort »
   sur le journal. Le compteur `boots` est le seul signe de vie du nouveau binaire (il n'avance que
   s'il atteint `reconcile`) :
   - pas de journal, ou `staged` → rien n'a basculé, rien à faire ;
   - journal illisible ou incohérent, ou service qui désigne un binaire étranger → **on ne touche à
     rien** (jamais d'action d'après un journal douteux ; mêmes contrôles `load_checked` /
     `ImageSwitch::accepts` que l'agent) ;
   - service qui désigne déjà l'ancien binaire → le nouveau s'est remis en arrière lui-même (ou la
     bascule n'a jamais eu lieu) : le gardien démarre seulement le service s'il est arrêté ;
   - service qui désigne le nouveau binaire et `boots` qui avance → le nouvel agent est dans notre
     code, **sa** règle s'applique (délai, `MAX_BOOTS`) : le gardien réarme son délai et attend ;
   - aucun signe de vie pendant `rollback_after` (borné 30 s – 1 h) **+ 120 s** (30 s d'attente du
     SCM, 60 s de relance au plus, 30 s de marge) → le gardien remet l'ancien binaire
     (`ImageSwitch::restore`), termine les processus du nouveau binaire (un processus figé avant le
     SCM n'obéit à aucun ordre), arrête le service s'il tourne encore (ordre, puis fin forcée), le
     démarre.
4. **Pas de contradiction avec la règle interne.** Le délai du gardien est strictement plus long que
   celui du nouvel agent, compté depuis le même démarrage : un nouvel agent vivant mais qui ne se
   connecte pas se remet en arrière lui-même avant que le gardien n'agisse ; une boucle de plantages
   après `reconcile` fait avancer `boots` et laisse `MAX_BOOTS` conclure. Le gardien ne prend la main
   que lorsque le nouveau binaire ne donne plus aucun signe de vie, y compris s'il se fige **dans**
   notre code (le délai interne, porté par son propre processus, ne tourne plus).
5. **Fin.** Le journal reste `committed` après une restauration par le gardien : l'ancien agent
   relancé le lit, constate que sa version n'est pas la cible, nettoie et rapporte `RolledBack`
   (aucun code serveur nouveau). Le gardien se désenregistre lui-même à la fin de son travail
   (`DeleteService`, effectif à la fin du processus), **seulement si le service désigne son propre
   binaire** (`forget_recovery(me)`, `recovery_is_own`) : un gardien périmé ne supprime jamais le
   service d'un gardien plus récent. Dans ce cas (service réarmé sur un autre binaire, possible
   seulement depuis un ancien agent sans ce correctif), il sort **en erreur** : un arrêt propre ne
   déclencherait aucune action de récupération et laisserait arrêté le gardien plus récent ; en
   erreur, le SCM relance le service, donc le binaire qu'il désigne. Le gardien est désenregistré
   aussi par le nouvel agent à la confirmation (**avant** la suppression de l'ancien binaire, qu'il
   verrouille ; au mieux, la mise à jour suivante rattrape un échec), par l'ancien à
   l'abandon, au démarrage sans journal (gardien resté d'une coupure), par `install` (reste d'une
   installation précédente) et par `uninstall` (avant les binaires). Arrêté par l'arrêt de la
   machine, il reste enregistré et reprend au démarrage suivant (sans état sur disque : il repart de
   son propre démarrage avec un instantané de `boots`). Restauration impossible : il sort en erreur,
   le SCM le relance.

**Sous-commande `recover`.** Aucune option ni secret (toute option est refusée) : elle lit
`agent.toml` (répertoire vérifié comme pour `service`) et `update.json`. Elle ne peut que remettre
le binaire précédent **désigné par le journal et accepté par `ImageSwitch::accepts`** (un binaire de
l'agent, dans le répertoire d'installation, autre que le candidat), terminer les processus du binaire
remplacé et relancer le service. Elle est idempotente (relancée, elle ne trouve plus rien à faire) et
journalise dans `C:\ProgramData\rmm\logs\agent-recovery.log`. Réservée au SCM, comme `service`.

**Limite.** Seul un ancien agent qui contient ce mécanisme arme le gardien : la mise à jour depuis
une version antérieure garde le cas résiduel d'origine (une fois). Sous Unix, le binaire est lancé de
la même façon en essai et en service (`run`) : le trou n'existe pas, pas de gardien.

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
    (`crates/agent-windows/src/update/mod.rs`), compilés aussi pour les deux cibles MSVC : ordre
    désarmement de tout gardien resté → armement → bascule → démarrage du gardien, gardien sur
    l'ancien binaire, annulation si le gardien ne s'enregistre ou ne démarre pas, désenregistrement
    à la confirmation, à l'abandon et au nettoyage ; **gardien resté d'une mise à jour précédente
    (toujours démarré) désarmé avant l'armement, le gardien qui tourne ensuite est celui de la
    nouvelle bascule** ; **gardien périmé qui ne se laisse pas désarmer → bascule refusée, rien
    d'autre tenté** ; le registre simulé refuse comme le SCM corrigé un armement sur un gardien
    encore enregistré et un démarrage d'un gardien déjà démarré ;
  - propriété du service gardien (`crates/agent-windows/src/service/mod.rs`) : un gardien périmé ne
    reconnaît pas la ligne du service d'un gardien plus récent (casse ignorée, ligne sans
    guillemets), et sort alors en erreur pour que le SCM relance le plus récent ;
  - gardien du retour arrière (`crates/agent/src/update/guard.rs` : machine à états ;
    `crates/agent/src/update/tests.rs` : de bout en bout sur un vrai système de fichiers, horloge
    figée) : binaire qui ne démarre jamais → restauré au délai exact, retour rapporté par l'ancien,
    gardien idempotent ; boucle de plantages après `reconcile` → `MAX_BOOTS` conclut, le gardien ne
    restaure rien ; nouvel agent vivant sans connexion → son délai passe avant celui du gardien ;
    confirmation → le gardien s'efface ; arrêt de la machine pendant la surveillance → reprise et
    restauration ; journal altéré → rien n'est touché ; délai du gardien > délai interne + 30 s +
    60 s pour toutes les bornes ;
  - ligne de commande `recover` sans option, lecture du binaire dans la ligne du service.
- **Windows réel** : construction des `.exe` par `agent-windows.yml` (vérification de compilation de
  `agent-windows-host`). La recette sur VM (procédure dans `docs/exploitation/binaires-agent.md`) reste
  à jouer : publication d'une version N+1, mise à jour, provocation d'un retour arrière. Le gardien a
  sa propre recette (`docs/recette/retour-arriere-scm.md`) : binaire de recette (feature Cargo
  `recette`, jamais livrée) qui réussit l'essai mais sort ou se fige sous le SCM.

## Côté serveur

Publication des versions (catalogue de l'instance, `rmm.agent_releases`, réservé à l'administrateur de
l'instance), campagnes par organisation (`rmm.agent_update_campaigns`, `rmm.agent_update_targets`,
couvertes par C3), déploiement progressif par le planificateur (`crates/server-tasks/src/campaigns.rs` :
au plus `batch_size` machines en vol, arrêt automatique quand `échecs × 100 > seuil × max(terminées,
min(lot, tentées))`), binaire servi par l'écouteur agents (`/packages/agent/{campagne}/{machine}/{jeton}`,
jeton lié à la cible). L'état rapporté par l'agent est enregistré par la passerelle **avant** sa
diffusion, sur la **seule tentative la plus récente** de la machine vers cette version (l'historique
d'une campagne passée n'est jamais réécrit) ; le succès est la reconnexion en version cible **d'un
agent hors période d'essai**, c'est-à-dire relancé par le gestionnaire de services après la bascule
(ci-dessous).

Bornes (revue de sécurité, migration `0008`) : chaque campagne a une **échéance** (`deadline_at`,
7 jours par défaut, de 1 heure à 90 jours) au-delà de laquelle ses machines non terminées sont closes et
elle passe `expired` ; le **retrait** d'une version est toujours possible (retrait d'urgence, portée de
l'instance) : il clôt les machines qui attendent ou reçoivent ce binaire dans toutes les organisations,
et le dépôt refuse dès lors de le servir. Test de bout en bout :
`crates/server/tests/agent_update_e2e.rs` (succès, binaire altéré refusé, retour arrière rapporté et
campagne arrêtée).

### Succès côté serveur : la connexion de l'agent relancé, pas celle du candidat

**Le défaut** (n° 1 de la recette du gardien, `docs/recette/retour-arriere-scm.md`). Le candidat en
période d'essai se connecte en annonçant la version cible ; la passerelle l'écrivait dans
`machines.agent_version` et le planificateur (`close_campaign_targets`, qui compare cette colonne à
la version de la campagne) déclarait la cible `succeeded` et la campagne `completed` une dizaine de
secondes après l'envoi, avant toute bascule. Un retour arrière rapporté ensuite réécrivait la cible
mais laissait la campagne close (seuil d'arrêt inopérant, lot suivant parti sur un faux succès) ; sans
rapport de l'ancien agent, le faux succès restait.

**Options.** (1) Un nouveau rapport `Confirmed` envoyé par le nouvel agent après sa confirmation :
une version cible antérieure à ce message (rétrogradation, levier de reprise) ne l'enverrait jamais et
finirait en faux échec, et il doublerait ce que prouve déjà sa poignée de main. (2) **Retenue** : le
candidat annonce son essai dans la poignée de main (`AgentInfo::on_probation`, posé quand
`RMM_AGENT_PROBATION_MARKER` l'est). La passerelle met alors seulement la machine en ligne, sans
écrire ni sa version ni ses fonctions : `machines.agent_version` reste la version **installée**. Le
succès vient de la première connexion d'un agent hors essai en version cible, c'est-à-dire de l'agent
relancé par le gestionnaire de services après la bascule, exactement l'événement qui confirme la
mise à jour côté agent (étape 6 : première poignée de main → confirmation). La règle du planificateur
est inchangée ; son entrée est juste. La cible reste en vol pendant l'essai, la bascule et la
confirmation ; `lost_after` (deux délais + la marge de résultat, une heure par défaut) couvre déjà le
délai du gardien (+ 120 s). Un nouveau binaire qui échoue sous le gestionnaire de services aboutit au
`RolledBack` de l'ancien agent, ou, sans rapport (journal altéré), à `failed` au bout de `lost_after` :
plus jamais à un succès.

**Compatibilité.** Le champ est facultatif (absent = faux) et n'est pas écrit hors essai : la poignée
de main d'un agent ordinaire est inchangée ; un serveur antérieur ignore le champ. C'est le
**candidat** (version cible) qui l'envoie, pas l'ancien agent : toute campagne vers une version qui
contient ce changement est protégée, quelle que soit la version de départ. Une campagne vers une
version **antérieure** (rétrogradation) garde l'ancien comportement : sa connexion d'essai vaut
succès.

**Défense en profondeur.** Un échec (`RolledBack`, `Rejected`, erreur) qui réécrit la cible d'une
campagne déjà `completed` fait jouer le seuil comme s'il était arrivé à temps : si le seuil est
dépassé, la campagne passe `stopped` (cause « … après la clôture (échec rapporté tardivement) »,
arrêt journalisé `agent_update.campaign.stop` avec `late: true`). Une campagne close n'a plus de
machine en attente : rien d'autre ne change. La campagne est verrouillée avant la cible, dans l'ordre
du planificateur. Le cas d'un candidat antérieur au champ **sans** rapport de l'ancien agent reste un
faux succès : limite connue, qui disparaît avec les versions qui annoncent leur essai.

Tests (`seve test`, job `rust-db`, vraie base) : `crates/server-gateway/tests/mise_a_jour_essai.rs`
(connexion d'essai → cible en vol, version installée inchangée ; agent relancé → `succeeded`,
campagne `completed` ; retour arrière après une connexion d'essai → `rolled_back`, campagne
`stopped` ; candidat sans le champ → ancien succès, puis retour arrière tardif → campagne `stopped`),
`crates/server-core/tests/db_mises_a_jour.rs` (`un_retour_arriere_apres_la_cloture_fait_jouer_le_seuil` :
arrêt au seuil, campagne laissée close sous un seuil de 100 %, un seul arrêt journalisé), tests
unitaires du champ (`crates/protocol/src/handshake.rs`) et de la première écriture de session
(`crates/server-gateway/src/session.rs`).

## Ce qui reste à prouver

- Sur Windows réel : que l'objet de travail emporte l'assistant de bureau d'un candidat (procédure :
  `docs/exploitation/binaires-agent.md` §6). La relance du SCM sur le **nouveau** chemin du binaire
  après la bascule est constatée (recette du gardien, 2026-11-28 : 7031 puis démarrage de
  `rmm-agent-<version>.exe` à 5, 30 ou 60 s selon le compteur d'échecs).
- Le gardien sur une machine **x86_64 réelle**. Il a été vérifié le 2026-11-28 sur la VM Windows 11
  ARM64, en aarch64 et en x86_64 émulé (`docs/recette/retour-arriere-scm.md`, « Résultats ») : sortie
  et blocage avant `StartServiceCtrlDispatcher` rattrapés en 180,8 s (délai attendu : 60 + 120 s),
  désenregistrement à la confirmation, reprise après une coupure brutale (180,8 s après le
  redémarrage du gardien), journal altéré laissé intact. L'absence d'action corrective du SCM sur un
  échec de démarrage est **constatée** : 7000/7009 (1053), jamais 7031, aucune relance. Reste non
  exercée sur Windows réel : la terminaison d'un processus figé par le gardien (le SCM de cette build
  l'a terminé lui-même au bout de 30 s).
- Côté serveur, le correctif du défaut n° 1 (« Succès côté serveur ») est **vérifié sur VM** le
  2026-11-28 (`docs/recette/retour-arriere-scm.md`, « 2e passe ») avec un serveur, une version N et
  une version de recette construits sur `6d4445d` : pendant l'essai (`on_probation: true` dans la
  poignée de main) et les 180 s du gardien, cible `verified`, campagne `running`,
  `agent_version` = N ; après le retour arrière, cible `rolled_back` et campagne `stopped` (seuil) ;
  en cas de succès, `succeeded` au passage du planificateur qui suit la connexion du service relancé
  sur `rmm-agent-<version>.exe` (9 s après elle, 70 s après l'envoi). Reste non vérifié sur VM : la
  fin en `failed` au bout de `lost_after` quand l'ancien agent ne rapporte rien (journal altéré).
- Le désarmement d'un gardien resté d'une mise à jour précédente (correctif du 2026-11-28, `57a189f`)
  est **exécuté sur VM** le 2026-11-28 (`docs/recette/retour-arriere-scm.md`, « 3e passe », N et
  version de recette construits sur `0fc9f65`, aarch64, cas A aussi en x86_64 émulé), avec un faux
  service `rmm-agent-recovery` enregistré à la main : `clear_recovery` sans gardien (sans effet,
  silencieux), sur un gardien arrêté (désarmé en moins de 0,5 s, puis gardien **créé** et retour
  arrière en 180,8 s), sur un service bloqué en `START_PENDING` (arrêt effectif attendu, bascule
  retardée de ~28 s, puis cas A normal), au-delà du délai (`ServicesPipeTimeout` porté à 120 s :
  bascule refusée, cible `rejected`, service principal inchangé) et à la confirmation (gardien en
  cours arrêté, supprimé et disparu en 0,5 s) ; `forget_recovery(me)` sur son propre service (gardien
  démarré sans bascule en cours : `NothingToDo`, service supprimé ; gardien qui restaure). Restent
  **non exercés sur Windows** (non reproductibles sans modifier le code) : le refus de
  `ERROR_SERVICE_ALREADY_RUNNING` par `start_recovery`, celui d'un service encore enregistré par
  `arm_recovery` (`RecoveryStillRegistered`) et la branche `NotOwn` de `forget_recovery`
  (gardien périmé qui sort en erreur), couverts seulement par les tests unitaires.
