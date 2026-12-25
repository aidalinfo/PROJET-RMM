# Recette — installation, restauration et reprise sur un banc local (issue #79)

> **Répétition de l'éditeur.** Jouée par un agent de l'éditeur, sur des machines virtuelles locales et jetables, avec
> des données fictives. Elle sert à trouver les défauts des guides avant l'essai. Elle ne vaut **ni** l'essai par un
> tiers ([protocole](../certification/cspn/21-essai-installation-et-reprise.md)), **ni** un résultat sur la version
> candidate, qui n'existe pas encore.

## Banc

| Élément | Valeur |
| --- | --- |
| Date | 25 décembre 2026, de 18 h 45 à 19 h 05 UTC environ |
| Version | 0.17.24, commit `442640e354f3213ded7205e6b2e0d45e3be1eea4`, dernière publiée |
| Paquet | assemblé par `paquet-livraison.mjs`, statut « essai, pas un candidat » |
| Hôtes A et B | deux VM KVM x86_64, 3 Go, Debian 13.8, noyau 6.12.122 (image officielle, SHA-512 vérifiée), Docker 29.10.2, Compose 5.8.1, magasin d'images containerd |
| Autres VM | un poste d'exploitation (DNS du banc, coffre des clés, seule adresse autorisée sur la console) et quatre postes **Linux** Debian 13 |
| Domaine | privé, certificat de l'autorité interne de Caddy : aucun ACME, aucun nom public |
| Parc | p1 dans « interne » ; p2 et p3 dans « cliente » ; p4 enrôlé après la sauvegarde |

| Image | Empreinte |
| --- | --- |
| `rmm-server` | `sha256:61e0595ee738648b10f2f006f42fd1e0ea9d830b2484bc7e224ce737b1424131` |
| `rmm-console` | `sha256:ca366dfad6aa3a116aff7dc7bd3658200f12b4dcebd7dd3834092b36a3430237` |
| `rmm-caddy` | `sha256:127108f00ccb2f89dd136555c7d47c3f7070ee131eb03fc2e05f3dca1857e4b1` |
| PostgreSQL 17.12 | `sha256:97fb53376be3e4fb1a8a61421daa69dcc3bf2fa39bda3259f5245f9a455af1a9` |

Les durées sont celles d'un petit parc presque vide, sur un seul poste : elles ne prédisent rien d'une instance réelle.

## Installation (A)

| Essai | Résultat |
| --- | --- |
| Contrôle du paquet, commit des sources | conforme |
| Préparation de l'hôte | 72 s sur A, 42 s sur B |
| `check --profil cspn` avant démarrage | code 0, alerte N13 (pas de clone git) |
| Démarrage | pile lancée en 13 s, « prêt » à 14 s |
| Amorçage | 9 éléments créés, 2 s |
| Enrôlement de p1, p2, p3 | en ligne en quelques secondes, chacun dans son organisation ; jeton effacé du poste |
| Ports TCP vus de l'extérieur (65 535) | 22, 80, 443 |
| Adresse interdite, avec ou sans `X-Forwarded-For` forgé | 403 |
| Secrets dans les journaux et les arguments | 0 |
| `install.sh check` | échec « HTTP 000 » tant que l'hôte ne reconnaît pas l'autorité interne ; code 0 ensuite. Propre au domaine privé du banc |

## Sauvegarde et restauration (B)

| Essai | Résultat |
| --- | --- |
| Sauvegarde, p3 éteint | quatre archives, manifeste signé, 2,4 s ; `version_depot=inconnue`, attendu sans clone git |
| `verifier.sh` hors du serveur, avec les clés | conforme |
| Séparation des clés | la clé de la base n'ouvre pas le matériel ; celle du matériel n'ouvre ni la base, ni `.env`, ni les paquets |
| Refus R-a à R-h du protocole | codes attendus (4 ou 5) ; aucun `.env`, conteneur ou volume créé |
| Configuration signée contenant `COMPOSE_FILE` | refus, code 5 |
| Images absentes et registre injoignable | échec avant toute donnée ; mais `.env` reste : à retirer avant de relancer |
| Essai isolé du matériel | réussi, volume d'essai supprimé |
| Restauration complète sur B | code 0 en 16,5 s ; empreinte du certificat identique à celle de A |
| Ce qui est revenu | p1 désactivé redevenu actif, membre retiré présent, jeton révoqué valide ; un jeton d'API signé par une clé révoquée après la sauvegarde **accepté de nouveau** |
| Sessions de la console | purgées : l'ancienne est refusée |
| Révocations refaites avant le DNS | p1 resté hors ligne après la bascule (son message de refus n'a été lu que sur A) ; ancien jeton d'API refusé (401) |
| Bascule du DNS | p2 de retour en 20 s, dans « cliente » |
| p3, éteint pendant la sauvegarde et la restauration | de retour 6 s après son démarrage, dans « cliente » |
| p4, enrôlé après la sauvegarde | refusé (`EnrollmentRefused`) ; en ligne après `uninstall --purge` et nouveau jeton |
| A rallumé, hors DNS | sa pile redémarre seule, avec la même identité |

R-f et R-g ont été joués avec des manifestes datés de 40 jours et signés par une clé de test, faute de vraie sauvegarde
ancienne.

## Reprises (C)

| Cas | Résultat |
| --- | --- |
| C1 Liste d'adresses de l'instance | 403, puis accès rétabli en corrigeant la plage (2 s) |
| C2 Liste d'une organisation | « cliente » refusée, « interne » accessible ; rétabli par la CLI, une fois `amorcage/` recréé (écart 1) |
| C3 Empreinte d'image fausse | `pull` et `up` en échec, l'ancienne version tourne toujours |
| C4 0.17.23 vers 0.17.24, puis retour | montée en 2 s, images déjà chargées ; retour arrière en 17,7 s, même empreinte. Aucune migration entre ces deux versions |
| C5 Agent publié sous une fausse version | `rolled_back` après 60 s, campagne arrêtée d'elle-même, poste resté en ligne avec l'ancien agent |
| C6 Perte de `rmm_server-data` | démarrée sans restaurer, la pile prend une autre identité et les postes la refusent ; restaurer par-dessus est refusé (code 5) ; après la procédure, même empreinte, 2,6 s |
| C7 Perte de `rmm_packages-data` | paquet remis et contrôlé, déploiement réussi sur p2 |
| C8 Perte de `rmm_db-data` | restaurée en 17,5 s ; les trois postes attendus en ligne 8 s après |
| C9 Identité du serveur compromise | nouvelle empreinte refusée par les postes ; p2 en ligne après réinstallation, sous une **seconde** fiche |
| C10 `BETTER_AUTH_SECRET` changé | ancienne session refusée, connexion possible, mots de passe inchangés |

## Écarts trouvés

| # | Écart | Suite |
| --- | --- | --- |
| 1 | Après une restauration, la CLI de secours `console-admin` ne démarrait pas : le dossier `amorcage/` manquait. La seule reprise d'une liste d'organisation, et la création d'un administrateur de secours, étaient donc bloquées | corrigé : `restaurer.sh` le recrée vide (0700) ; `installation.md` § 11. **Rejoué** |
| 2 | Le guide 06 ne disait pas comment installer depuis le paquet remis | corrigé : § 4, voie A. **Rejoué** en extrayant les commandes du guide |
| 3 | Le paquet ne contenait pas les guides que 06 et 07 font suivre | corrigé : `paquet-livraison.mjs`. **Rejoué** : guides présents |
| 4 | Rien ne demandait de refaire les révocations après une restauration | corrigé : message de `restaurer.sh`, `sauvegarde.md` § 5, guide 07 § 9 et § 10. **Rejoué** (message) |
| 5 | Aucune procédure pour la perte du seul dépôt de paquets, ni de tableau par volume | corrigé : `sauvegarde.md` § 7. **Rejoué** en extrayant les commandes du guide |
| 6 | Changement de `BETTER_AUTH_SECRET` : le signal envoyé avant que la console réponde laisse l'API refuser les jetons | corrigé : `cles-de-jetons.md`. Ordre corrigé non rejoué |
| 7 | L'image PostgreSQL n'est pas dans le paquet : il faut joindre Docker Hub | **choix de l'éditeur** (guide 06 § 10) |
| 8 | Page de connexion restée ouverte pendant une restauration : la première connexion réussit mais ne tient pas, la seconde passe. L'audit de la connexion relit l'ancien cookie et l'efface | non corrigé ici, défaut de la console à traiter à part ; signalé par `restaurer.sh` |

## Non joué

ACME et DNS publics, IPv6 public réel, agent Windows x86_64 (seul agent du profil), navigateur et double
authentification, SMTP, perte de `caddy-data`, montée de version avec migration, signatures de l'agent, relecteur
extérieur.
