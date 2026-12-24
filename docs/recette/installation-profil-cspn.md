# Recette — installation du profil candidat CSPN sur un hôte vierge (issue #71)

> **Ce que cette recette n'est pas.** Elle a été jouée par un agent de l'éditeur, sur une machine virtuelle
> locale, sans domaine public. Elle ne vaut ni relecture extérieure, ni résultat d'évaluation : TEST-01,
> TEST-15, TEST-16 et TEST-35 du [plan](../certification/cspn/08-plan-evaluation-et-recette.md) restent à
> produire sur la version candidate.

Guide suivi : [`06-installation-securisee.md`](../certification/cspn/06-installation-securisee.md), écrit et
corrigé au fil de cette recette.

## Banc

| Élément | Valeur |
| --- | --- |
| Date | 23 décembre 2026 |
| Hôte | VM KVM x86_64 jetable, 4 vCPU, 4 Go ; image Debian 13 « genericcloud » amd64 officielle, SHA-512 vérifiée ; Debian 13.8, noyau 6.12.122 |
| Docker | Engine 29.10.2, Compose 5.8.1 (dépôt apt de Docker) |
| Code et images | tag `v0.17.20`, commit `ff711e80a800e60baa1b3e98e8475f042e26a7f0` ; images publiques par empreinte (guide § 1) |
| Configuration | `.env.cspn.example`, avec `RMM_DOMAIN=rmm.localhost` (autorité interne de Caddy, aucun ACME) |
| Clients | deux espaces de noms réseau de la VM, routés vers une adresse « publique » de l'hôte : « autorisé » (`203.0.113.2`, `2001:db8:10::2`) et « interdit » (`198.51.100.2`, `2001:db8:66::2`) |

## Résultats

| Essai | Résultat |
| --- | --- |
| Empreintes d'images non remplacées | refus de `docker compose up`, aucun conteneur créé |
| Démarrage | pile lancée en 10 s ; `db-roles` et `console-migrate` sortent en 0 ; `readyz` : « prêt » |
| Amorçage | 6 éléments créés, mot de passe par l'entrée standard ; `.env` en 600, `amorcage/` en 700, jeton en 600 |
| Ports, 65 535 TCP, IPv4 et IPv6, des deux réseaux | 22, 80 et 443, **plus 5355** (LLMNR de Debian). Après l'étape 2.2 du guide : 22, 80, 443 |
| Accès routé direct aux adresses des conteneurs (80, 443, 2019, 3000, 5432, 8080, 8443, 9464) | aucun port ouvert |
| Réseau autorisé / interdit sur `/login` | 200 / 403, en IPv4 et en IPv6 |
| `X-Forwarded-For`, `X-Real-IP` et `Forwarded` forgés depuis le réseau interdit | 403 partout où la liste s'applique, IPv4 et IPv6 |
| `X-Forwarded-For` forgé par un autre conteneur, directement vers la console | 403, adresse retenue : celle du conteneur |
| Adresse vue par Caddy | celle de chaque client, IPv4 et IPv6. Une requête lancée depuis l'hôte lui-même (`install.sh check`) apparaît sous la passerelle interne `fd72:6d6d::1`, et reçoit 403 |
| Chemins hors liste d'IP | `/d/…` 200, webhook Stripe 404, formulaire public 503 : exemptions permanentes, à traiter par #65 |
| Passage TCP des agents | certificat de `rmm-server` vu des deux réseaux, IPv4 et IPv6 |
| Comptes d'exécution | 65532 (serveur, console), 999 (base), root (Caddy) ; capacités effectives nulles sauf `NET_BIND_SERVICE` pour Caddy ; aucun gain de privilège |
| Rôles SQL | `rmm` sur `auth` seul ; `rmm_console_data` et `rmm_server` sur `rmm` seul ; aucun superutilisateur applicatif |
| Comptes de test | un seul compte, celui de l'amorçage ; `db:seed` refusé par l'image de production |
| Secrets dans les arguments | 0 sur 128 relevés de tous les processus pendant l'amorçage et une recréation complète de la pile |
| Secrets dans les journaux des conteneurs et de l'hôte | 0 |
| Secrets dans les images (configuration, historique, toutes les couches décompressées) | 0 sur les quatre images |
| Secrets factices dans le contexte de construction de Caddy (`.env`, copies, `amorcage/`, sauvegardes) | aucun transmis ; seul le fichier témoin non exclu l'est |
| Redémarrage de l'hôte | services revenus seuls, liste d'IP et empreinte du certificat inchangées |
| Contrôles du guide § 7.1 et § 7.3, extraits du document et exécutés tels quels | tous conformes |
| `install.sh check` | code 0 ; avertissement attendu sur le certificat de l'autorité interne, valable 12 h |
| `install.sh update` avec des images par empreinte | refus, code 5, `.env` inchangé |

## Contrôle automatique (24 décembre 2026)

`install.sh check --profil cspn`, développé après la première passe, joué sur une seconde VM jetable identique
(Debian 13, Docker 29.10.2, Compose 5.8.1, images 0.17.20), avec le script de la branche posé sur le dépôt au tag :

| Situation | Résultat |
| --- | --- |
| Modèle complété, avant tout démarrage | code 0, « pile arrêtée : seule la configuration écrite est contrôlée » |
| Pile en marche, conforme | code 0 |
| Liste d'IP vidée dans `.env` | code 1, N1 ; les conteneurs restés sur l'ancienne valeur sont signalés |
| Pile lancée avec la liste vide, puis `.env` corrigé sans relance | code 1 : Caddy et la console ne tournent pas avec la configuration écrite |
| Pile lancée avec `docker-compose.local.yml` | code 1, N11 |
| Retour à la configuration conforme | code 0 |

Dans tous ces cas la pile a démarré : le contrôle n'empêche rien. Les autres règles sont couvertes par les tests
automatisés (`deploy/tests/run.sh`, faux Docker mais vrai `docker compose config`).

## Témoins et limites

**Témoins.** Un secret placé exprès dans les arguments d'un processus a été détecté par le même relevé, et un
secret placé dans une image par le même balayage. Un relevé toutes les 100 ms peut manquer un processus plus
bref.

Le comportement de chaque combinaison non admise est au § 8 du guide. N1, N2, N4 à N8, N11 et l'absence
d'effet de `RMM_TRUSTED_PROXIES` ont été joués ; N3, N9, N10 et N12 à N16 viennent de la lecture du code.

## Non joué

Certificat ACME et DNS publics, réseau IPv6 public réel, agent Windows, navigateur, SMTP, sauvegarde et
restauration sous ce profil, SSH restreint par un pare-feu externe, équipe extérieure.

## Fiche du relecteur extérieur

La personne n'a pas participé au développement. Elle reçoit le manifeste, le guide 06, l'accès au dépôt et
aux images, et **aucune aide orale**. Toute question posée est un défaut du guide, à consigner.

| Champ | À remplir |
| --- | --- |
| Nom, organisation, absence de lien avec le développement | |
| Date, version, commit et empreintes reçus | |
| Hôte (OS, noyau, Docker, Compose), domaine et réseaux utilisés | |

| Étape du guide | Réussie / échouée / non jouée | Durée | Écart, question ou commande modifiée |
| --- | --- | --- | --- |
| § 2 Préparer l'hôte | | | |
| § 4 Vérifier les fournitures | | | |
| § 5 Configurer | | | |
| § 6 Démarrer, amorcer, se connecter, activer la double authentification | | | |
| § 6 Enrôler un poste Windows x86_64 | | | |
| § 7.1 Contrôles sur l'hôte | | | |
| § 7.2 Réseau autorisé et réseau interdit, IPv4 et IPv6 | | | |
| § 7.3 Secrets | | | |
| § 11 Sauvegarde puis restauration sur un second hôte | | | |

Conclusion : installation menée à partir des seules fournitures, oui ou non. Signature et date.
