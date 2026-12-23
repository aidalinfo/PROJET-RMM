# ADR 0039 — Annulation d'une installation de paquet en cours

- **Statut :** proposée (à valider par le commanditaire à la relecture de la PR)
- **Date :** 22 décembre 2026
- **Tâche Sève :** `t_mxyoov69xiku` (issue #339)
- **Points du CDC :** §6.2 (lot 5), S8 (journalisation), §7.5 (cloisonnement)

## Contexte

Annuler un déploiement ne closait que les machines en attente. Un installeur bloqué (EXE lancé sans option
silencieuse) tournait jusqu'à son délai, et la cible restait « en cours » jusqu'à l'échéance (délai + 1 h),
même après un redémarrage de l'agent. L'objet de travail Windows contenait déjà l'installeur et ses enfants,
mais rien ne le déclenchait : aucun ordre d'annulation dans le protocole, aucun registre des installations
dans l'agent.

## Options pour une installation dont l'agent n'a plus trace

1. **Le serveur la déduit** (l'agent liste ses installations à la connexion, le reste est perdu). Écarté : le
   serveur réserve une machine **avant** d'envoyer l'ordre ; un ordre en route passerait pour perdu, et une
   nouvelle tentative lancerait deux installeurs.
2. **L'agent la rapporte (retenu).** Un témoin par tentative, posé avant l'installation. L'issue s'y écrit dès
   qu'elle est connue ; au démarrage, un témoin sans issue devient un échec « issue inconnue ».

## Décision

- **Ordre `CancelDeployment { deployment_id }`**, envoyé aux seuls agents qui annoncent
  `deployment_cancel`, pour les seules cibles en cours d'un déploiement de paquet annulé de l'organisation.
  L'API l'envoie aussitôt, le planificateur le renouvelle tant que la cible est en cours (agent hors ligne,
  message perdu) ; il est sans effet s'il est rejoué.
- **L'agent n'arrête que l'installation inscrite sous cet identifiant** : jamais de recherche par nom, chemin
  ou PID. Une annulation arrivée avant l'ordre le fait refuser.
- **Résultat `Cancelled { detail }`** : la cible devient « annulé », avec un détail qui dit ce qui a été arrêté.
- **Accusé de réception `PackageResultRecorded`.** Écrire dans la connexion ne prouve pas que le serveur a
  enregistré (coupure, serveur arrêté, connexion morte). L'agent renvoie donc ses issues connues à chaque
  connexion, et en réponse à une annulation, jusqu'à cet accusé ; un doublon est sans effet. Le serveur
  l'envoie après l'enregistrement, aux seuls agents qui annoncent `deployment_cancel`.
- **Linux et macOS : jamais d'interruption une fois `apt-get`, `dnf` ou `installer` lancé.** `apt-get` met dpkg
  dans une autre session : signaler son groupe ne l'arrête pas, et l'agent afficherait un arrêt faux. L'atteindre
  (ou tuer `dnf`, qui écrit lui-même) laisserait un paquet à moitié posé. Mesuré le 22 décembre 2026 en tuant le
  groupe du gestionnaire pendant le script d'un paquet (run Sève `r_61yu0yvqycu7k0w5`) : sur Debian 12 et 13,
  Ubuntu 24.04 et 26.04, dpkg continue seul, finit le script et laisse le paquet `half-configured` ; sur Rocky
  et AlmaLinux 9, Fedora 44 et 45, le script est coupé et `rpm -q` dit pourtant le paquet installé. L'annulation agit donc avant ce
  lancement ; ensuite l'agent répond `StopTooLate`, laisse finir et rend la vraie issue. Prix accepté :
  l'attente du verrou de dpkg (5 min au plus) et le téléchargement des dépendances ne s'annulent pas non plus.
- **macOS : pas deux `installer` sur le même paquet.** Lancé dans son groupe, il survit à l'arrêt de l'agent :
  une nouvelle tentative attend sa fin avant de télécharger. Annulée pendant cette attente, elle dit que
  l'installeur précédent tourne encore, pas que rien n'a été exécuté.
- **Windows : arrêt annoncé avec sa limite.** L'objet de travail termine l'installeur et ce qu'il a lancé, mais
  MSI, winget et un EXE qui embarque un MSI confient une partie du travail à un service qui n'en fait pas
  partie : le motif le dit toujours. Une installation de correctifs Windows ne s'interrompt pas.

## Conséquences

- Agent ancien : rien ne lui est envoyé, le journal dit que l'installation se poursuit.
- Après une interruption, une nouvelle tentative part s'il en reste, comme pour tout échec.
- « Relancer » remet le rang de la tentative à zéro. L'ordre porte donc un numéro propre à chaque envoi, tiré de
  la date d'envoi et du rang : un ancien résultat renvoyé ne clôt pas la nouvelle tentative. Les agents en place
  le recopient tel quel. Reste accepté le rang seul, pour un ordre parti avant la mise à jour du serveur : pour
  cet ordre-là seulement, un résultat très tardif après « Relancer » peut encore être pris pour le nouveau.
- L'accusé couvre les résultats de **paquets**, pas ceux des correctifs Windows, ni un ordre refusé sans rien
  lancer : perdus, ils attendent toujours l'échéance. Si la base refuse l'écriture sans que la connexion
  tombe, le renvoi attend la prochaine connexion, ou la prochaine annulation.
- La console lit la dernière réponse à une demande d'arrêt dans le journal du déploiement, à chaque lecture des
  cibles ou d'une cible.
  Aucun index ne porte sur la machine ni le type d'événement : le coût suit la taille de ce journal. Un index
  demanderait une migration, écartée ici.
- **Test réel :** tests automatiques côté agent et serveur ; `test-install.sh` observe le vrai `apt-get`/dpkg et `dnf` en
  pleine écriture dans chaque distribution. Le comportement sur un
  vrai Windows reste à recetter : [`lot5-annulation-windows.md`](../recette/lot5-annulation-windows.md).
