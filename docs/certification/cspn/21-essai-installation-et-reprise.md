# Essai d'installation, de restauration et de reprise par un tiers

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-REPRISE-001 |
| Révision / date | 0.1 — 25 décembre 2026 |
| État | Protocole prêt à jouer, **non joué par un tiers**. Répété par l'éditeur sur la 0.17.24 ([compte rendu](../../recette/installation-reprise-banc-local.md)) : cette répétition ne vaut pas l'essai |
| Cas couverts | TEST-01, 02, 38, 39, 40, 41 ; en partie TEST-23 et 45 ([plan](08-plan-evaluation-et-recette.md)) |
| Chantier | [#79](https://github.com/pulsemyit/Palmi/issues/79) |

But : prouver qu'une personne étrangère au projet installe le produit, le sauvegarde, le perd et le retrouve avec les
**seules fournitures remises**, sur la version candidate.

## 1. Règles

- Le relecteur n'a participé ni au code, ni aux guides, ni à ce protocole. Il ne reçoit **aucune aide orale**.
- Toute question, commande modifiée ou étape devinée est un **défaut du guide** : la noter au procès-verbal (§ 7).
- Bloqué plus de 30 minutes : noter l'étape « échouée », puis demander l'aide par écrit. La question et la réponse
  sont jointes au procès-verbal.
- Données fictives, secrets créés pour l'essai, aucun serveur existant. Aucun secret dans le procès-verbal.
- Une étape non jouée s'écrit « non jouée », avec sa raison ; jamais « réussie » par déduction.
- Après correction d'un guide ou du produit, rejouer l'étape **et** celles qui en dépendent.

## 2. À réunir avant de commencer

| Quoi | Exigence | Qui |
| --- | --- | --- |
| Relecteur | À l'aise avec Linux et Docker ; indépendance écrite au procès-verbal | à désigner par l'éditeur |
| Hôtes A et B | Deux Linux amd64 **vierges** et distincts, 2 vCPU et 4 Go au moins, ports 80 et 443 joignables ; B éteint ou sans la pile au départ | à fournir |
| Poste d'exploitation | Linux ou macOS, hors des hôtes, avec `age`, `ssh-keygen` et un navigateur ; il garde le coffre des clés | relecteur |
| Postes P1 à P4 | Windows x86_64 du profil. P1 dans l'organisation « interne », P2 et P3 dans « cliente », P4 **non enrôlé** | à fournir |
| Réseaux | Un réseau autorisé sur la console et un réseau interdit | à fournir |
| Domaine | Un domaine d'essai dont le relecteur modifie `console.` et `agents.` (A, et AAAA si IPv6), durée de vie de 60 s | à fournir |
| Certificats | Émis par ACME : port 80 ouvert depuis Internet. Domaine privé : autorité interne de Caddy, à faire reconnaître par le poste et par l'hôte ; l'écrire comme limite | selon le domaine |
| Messagerie | Un relais SMTP d'essai | à fournir |

**Remis par l'éditeur** : le paquet de livraison de la version candidate et, **par un autre canal**, l'empreinte de
`SHA256SUMS`. Les guides sont dans `documents/` du paquet. Rien d'autre n'est nécessaire, sauf Docker, les paquets du
système et l'image PostgreSQL, pris chez leurs éditeurs ([06](06-installation-securisee.md) § 4 et § 10).

## 3. Partie A — installer

Chronométrer chaque étape. Les guides cités sont ceux du paquet.

| Étape | À faire | Attendu |
| --- | --- | --- |
| A1 | Vérifier le paquet : [06](06-installation-securisee.md) § 4, voie A. Refaire `sha256sum -c` sur une **copie** dont un octet a été changé | Empreinte et commit égaux à ceux reçus ; la copie altérée est signalée |
| A2 | Préparer les hôtes A **et** B : 06 § 2. Sur B, s'arrêter là | Versions relevées ; horloge synchronisée |
| A3 | Configurer et démarrer A : 06 § 5 et § 6. Créer deux organisations, « interne » et « cliente », et un jeton pour chacune | `check --profil cspn` sans écart refusé ; `readyz` : « prêt » |
| A4 | Se connecter, activer la double authentification, créer un technicien dans « cliente » | Connexion par mot de passe **et** code |
| A5 | Installer l'agent sur P1, P2, P3 avec le jeton de leur organisation : [`binaires-agent.md`](../../exploitation/binaires-agent.md) | Chaque poste en ligne dans **la bonne organisation**, et dans elle seule |
| A6 | Contrôles 06 § 7, depuis le réseau autorisé et le réseau interdit | Conformes ; écarts notés |
| A7 | Déposer un paquet logiciel dans « cliente » et lancer une commande sur P2 | Commande terminée, visible au journal d'audit |

## 4. Partie B — sauvegarder, perdre, restaurer

| Étape | À faire | Attendu |
| --- | --- | --- |
| B1 | Créer les clés : [`sauvegarde.md`](../../exploitation/sauvegarde.md) § 2 et § 2 bis. Deux paires age **différentes** (base, matériel) et une clé de signature. Clés privées age au coffre, jamais sur A | Sur A : clés publiques age et clé privée de signature (0600, root) seulement |
| B2 | Éteindre P3. Relever l'état (§ 6). Lancer `sauvegarder.sh`. Copier la sauvegarde hors de A | **Quatre archives** (`base.dump.age`, `materiel-crypto.tar.age`, `paquets.tar.age`, `configuration.env.age`), manifeste et signature |
| B3 | Sur le poste d'exploitation : `verifier.sh` avec les clés | « sauvegarde vérifiée » |
| B4 | Séparation : tenter d'ouvrir `materiel-crypto.tar.age` avec la clé de la base, et `base.dump.age` avec celle du matériel (`age -d -i <clé> <fichier> > /dev/null`) | Les deux refusent : « no identity matched » |
| B5 | **Après** la sauvegarde, sur A : enrôler P4, désactiver P1, retirer le technicien, révoquer un jeton. Noter ces gestes et leur heure **hors de A** | Effets constatés sur A |
| B6 | Éteindre A. C'est la perte totale : noter l'heure | Console injoignable, postes hors ligne |
| B7 | Sur B : 06 § 4 voie A, copier la sauvegarde et les clés | — |
| B8 | Sur B, les refus du § 4.1, avant toute restauration | Chaque refus au bon code ; rien d'écrit |
| B9 | Sur B : essai isolé du matériel (`sauvegarde.md` § 6), puis restauration complète (§ 5) | Code 0 ; empreinte du certificat **identique** à celle de A |
| B10 | **Avant le DNS** : constater ce que la restauration a ramené, puis refaire les gestes de B5 sauf P4 | P1 actif, technicien présent, jeton valide **avant** ; retirés de nouveau **après** |
| B11 | Basculer le DNS vers B, noter l'heure | P2 revient seul, en moins de 5 min, dans « cliente » ; P1 reste refusé |
| B12 | Rallumer P3 | Revient seul, dans « cliente » |
| B13 | P4, enrôlé après la sauvegarde : constater le refus, puis `uninstall --purge` et nouveau jeton | Refusé, puis en ligne |
| B14 | Comparer l'état au relevé de B2 ; se connecter avec un compte existant et son second facteur ; déployer le paquet de A7 sur P2 | Mêmes organisations, membres, machines, paquets ; déploiement réussi |
| B15 | Rejouer A6 sur B. Retirer les clés privées de B, créer une clé de signature, reprendre les sauvegardes | Conforme ; nouvelle sauvegarde vérifiée |

### 4.1 Refus à éprouver

Toujours sur une **copie** de la sauvegarde. Après chaque refus : ni `.env`, ni conteneur, ni volume.

| Refus | Comment | Code |
| --- | --- | --- |
| R-a Fichier altéré | Changer un octet de `base.dump.age` | 4 |
| R-b Manifeste modifié | Changer un chiffre de `manifeste.txt` | 4 |
| R-c Autre signature | Donner une autre clé publique | 4 |
| R-d Signature absente | Supprimer `manifeste.txt.sig` | 4 |
| R-e Sans signature ([#34](https://github.com/pulsemyit/Palmi/issues/34)) | R-d avec `--sans-signature` | 5 : affiche les images et s'arrête ; une fausse valeur de `--confirmer-images` est refusée aussi |
| R-f Sauvegarde ancienne sous un nom récent ([#35](https://github.com/pulsemyit/Palmi/issues/35)) | Donner au dossier d'une sauvegarde d'au moins deux jours le nom de celle du jour | 4 |
| R-g Sauvegarde trop vieille (#35) | Restaurer celle d'au moins deux jours avec `--age-max 1` | 5 |
| R-h Clés inversées | Échanger les deux clés privées age | 4 |

R-f et R-g demandent une sauvegarde prise au moins deux jours plus tôt : lancer `sauvegarder.sh` dès la partie A et la
conserver. Sinon, les noter « non joués ».

## 5. Partie C — reprises

À jouer sur B, une fois la partie B réussie. Prendre une sauvegarde avant de commencer.

| Cas | Provoquer | Reprendre | Attendu |
| --- | --- | --- | --- |
| C1 Verrouillé par la liste de l'instance | Mettre dans `.env` une plage qui exclut son poste, relancer `caddy` et `console` | [`installation.md`](../../exploitation/installation.md) § 11, point 2, en **corrigeant** la plage | 403, puis accès rétabli ; agents toujours connectés |
| C2 Verrouillé par la liste d'une organisation | Poser par la CLI une plage qui exclut son poste | § 11, point 3 | Cette organisation seule est refusée, puis revient ; cause au journal d'audit |
| C3 Mise à jour du serveur ratée | Remplacer l'empreinte de `RMM_SERVER_IMAGE` par des zéros, puis 06 § 11 | Remettre l'empreinte | Le `pull` et le `up` échouent ; l'ancienne version tourne toujours |
| C4 Retour arrière | Monter vers une autre version approuvée | `sauvegarde.md` § 8 | Version, données et empreinte d'avant ; agents revenus |
| C5 Mise à jour d'agent ratée | Publier un binaire sous une fausse version et lancer une campagne sur un poste, `rollback_after_secs` à 60 ([`binaires-agent.md`](../../exploitation/binaires-agent.md) § 6) | Rien à faire | `rolled_back`, campagne arrêtée, poste en ligne avec l'ancien agent |
| C6 Perte de `rmm_server-data` | Supprimer le volume | `sauvegarde.md` § 7 | Même empreinte ; agents revenus sans action |
| C7 Perte de `rmm_packages-data` | Supprimer le volume | § 7 | Déploiement du paquet réussi |
| C8 Perte de `rmm_db-data` | Supprimer le volume | § 7 | Données de la sauvegarde ; agents revenus |
| C9 **Compromission** de l'identité du serveur | Considérer la clé comme exposée | § 7, « Panne ou compromission » : nouvelle identité | Les postes **refusent** le nouveau serveur jusqu'à leur réinstallation |
| C10 Compromission de `BETTER_AUTH_SECRET` | Considérer le secret comme exposé | [`cles-de-jetons.md`](../../exploitation/cles-de-jetons.md) | Anciennes sessions et anciens jetons refusés ; second facteur à réenrôler |

C6 et C9 se ressemblent et s'opposent : après une **panne**, on restaure la même identité ; après une
**compromission**, la restaurer rendrait la main à l'attaquant. Le relecteur dit au procès-verbal si le guide lui a
permis de choisir sans hésiter.

## 6. Relevé d'état et verdict

À relever en B2, puis en B14 : organisations et leurs membres ; pour chaque poste, organisation, groupe, état et
version de l'agent ; jetons actifs et révoqués ; paquets ; nombre d'entrées du journal d'audit ; empreinte du
certificat des agents (`cert-fingerprint`).

**Réussi** si toutes les étapes A et B sont réussies sans aide, si aucun poste n'apparaît dans une autre organisation
que la sienne, si l'empreinte de B est celle de A, et si chaque refus du § 4.1 est constaté ou noté non joué avec sa
raison. **Réussi avec réserves** si un écart de guide a été corrigé puis l'étape rejouée. **Échoué** sinon.

Le verdict est celui du relecteur. Le mainteneur et le responsable sécurité décident ensuite de la clôture de #79.

Le procès-verbal signé reste **hors du dépôt**, qui est public. Il est résumé dans une fiche de recette par cas
([20](20-preuves-et-couverture.md) § 3), où le relecteur est désigné par sa fonction, avec l'empreinte de l'original.

## 7. Modèle de procès-verbal

À copier hors du dépôt et à remplir par le relecteur. Une case vide se lit « non renseigné ».

**Identification**

| Champ | Valeur |
| --- | --- |
| Relecteur : nom, fonction, organisation | |
| Lien avec le développement ou la rédaction (aucun, ou lequel) | |
| Témoin éventuel | |
| Dates et heures de début et de fin | |
| Version et commit complet | |
| Empreinte de `SHA256SUMS`, et canal par lequel elle a été reçue | |
| Empreintes de `rmm-server`, `rmm-console`, `rmm-caddy`, PostgreSQL | |
| Empreinte SHA-256 et signature de l'agent Windows | |

**Configuration**

| Champ | Hôte A | Hôte B |
| --- | --- | --- |
| Fournisseur ou matériel, vCPU, mémoire | | |
| Système, noyau | | |
| Docker Engine, Compose, magasin d'images | | |
| Empreinte du certificat des agents | | |
| Empreinte de `.env` expurgé de ses secrets | | |

| Champ | Valeur |
| --- | --- |
| Domaine, origine des certificats (ACME ou autorité interne) | |
| Réseaux autorisé et interdit, IPv4 et IPv6 | |
| Postes : édition et build de Windows, organisation | |
| Navigateur et version | |

**Résultats** — une ligne par étape A1 à A7, B1 à B15, R-a à R-h, C1 à C10.

| Étape | Réussie / échouée / non jouée | Début | Durée | Observé (codes, messages) | Écart, question ou commande modifiée |
| --- | --- | --- | --- | --- | --- |
| | | | | | |

**Durées de reprise**

| Mesure | Valeur |
| --- | --- |
| Installation, de l'hôte vierge à « prêt » (A2, A3) | |
| Sauvegarde (B2) | |
| Restauration, du lancement au code 0 (B9) | |
| Interruption totale, de l'arrêt de A au retour de P2 (B6 à B11) | |
| Retour de P2 après la bascule du DNS | |
| Retour de P3 après son rallumage | |

**État avant et après**

| Élément | B2, sur A | B14, sur B | Écart expliqué |
| --- | --- | --- | --- |
| Organisations, membres | | | |
| Postes et leur organisation | | | |
| Jetons actifs / révoqués | | | |
| Paquets | | | |
| Entrées d'audit | | | |

**Conclusion**

| Champ | Valeur |
| --- | --- |
| Mené avec les seules fournitures, sans aide : oui / non | |
| Panne et compromission distinguées sans hésiter : oui / non | |
| Verdict : réussi / réussi avec réserves / échoué | |
| Écarts à corriger, avec leur issue | |
| Pièces jointes et leurs empreintes (journaux expurgés) | |
| Date et signature du relecteur | |

## 8. Limites connues au 25 décembre 2026

- **#34 et #35 sont corrigées et fermées**, étiquetées « à recetter ». La répétition a constaté leurs refus. Reste hors
  du produit : une sauvegarde de moins de 30 jours, bien signée, mais qui n'est **pas la dernière**, est acceptée. La
  parade est le registre tenu hors du serveur (B10).
- Aucun renouvellement d'identité sans réenrôlement : l'[ADR 0041](../../adr/0041-transition-authentifiee-des-identites-du-plan-agent.md)
  n'est pas livrée. C9 impose de passer sur chaque poste.
- Aucun paquet **candidat** n'existe : la version n'est pas gelée ([10](10-configuration-et-livraison.md)).
- L'image PostgreSQL n'est pas dans le paquet : « seules fournitures » s'entend avec Docker Hub, tant que l'éditeur
  n'a pas tranché ([06](06-installation-securisee.md) § 10).
