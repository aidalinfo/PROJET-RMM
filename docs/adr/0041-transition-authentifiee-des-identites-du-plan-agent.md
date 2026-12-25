# ADR 0041 — Transition authentifiée des identités du serveur vers les agents

- **Statut :** acceptée le 24 décembre 2026, développement par étapes en cours. Tant que les étapes 1 à 6
  ne sont pas livrées, **le produit ne sait pas faire de transition**.
- **Date :** 24 décembre 2026
- **Tâche Sève :** `t_my0lf1zi71s5` (issue [#70](https://github.com/pulsemyit/Palmi/issues/70), AG-CRYPTO-01)
- **Points du CDC :** S3 (épinglage), S4 (identité de l'agent), S5 (jeton d'enrôlement), S8 (journalisation),
  B1 à B3 (matériel du serveur), §7.5 (cloisonnement)

## Contexte

Chaque agent épingle **un** certificat TLS (`agent.toml`) et enregistre **une** clé d'identité du serveur
(`server.pub`). Si l'un change, l'agent refuse le serveur jusqu'à une intervention sur le poste. L'état constaté
et ses tests sont dans le [document 04](../certification/cspn/04-mecanismes-cryptographiques.md), « Renouvellement
et révocation ».

Le but est de renouveler ce matériel sans toucher aux postes joignables, y compris après le vol des clés du
serveur, avec une surface assez petite pour être évaluée.

Vocabulaire :

| Symbole | Sens |
|---|---|
| **P** | Empreinte du certificat TLS du serveur |
| **K** | Clé d'identité Ed25519 du serveur |
| **R** | Clé de secours Ed25519, gardée hors ligne ; les postes n'en connaissent que la partie publique |
| Indice 1, indice 2 | Valeur actuelle, valeur suivante. (P, K) est le « couple » du serveur |

Hors périmètre : JWT et JWKS (#69), signature des binaires (#39), renouvellement automatique de la clé **de
l'agent** (il reste un réenrôlement, qui crée une nouvelle machine). L'agent Android n'a pas été étudié.

## Décisions du commanditaire

| Question | Réponse |
|---|---|
| Qui signe la transition ? | « Exiger les deux signatures : serveur et clé de secours » |
| Quand renouveler les clés du serveur ? | Sur incident, soupçon ou changement d'exploitant. Pas d'échéance fixe |
| Que renouveler si une clé du serveur est compromise ? | Tout, et écarter les anciennes sauvegardes |
| Comment traiter un poste qui a manqué l'annonce ? | « Le nouveau serveur lui remet l'annonce signée » |
| Comment inscrire la clé de secours sur les postes déjà installés ? | « Par le serveur, avec contrôle d'un échantillon sur place » |
| Comment garder la clé de secours ? | Deux modes au choix de l'exploitant : gardien distinct, ou une seule personne |
| Quel mode proposer par défaut à l'exploitant ? | « Gardien distinct de l'administrateur, l'autre mode restant possible » (25 décembre 2026) |
| Quels modes accepter en mode certifié ? | « Oui, les deux » (25 décembre 2026) : le dossier ne revendique que ce qui est vrai dans les deux |
| Que faire des postes douteux ? | « Les désactiver jusqu'à leur traitement » |
| Ajouter les deux garde-fous proposés sur les clés du serveur ? | Les deux. Détail en accès restreint, selon [SECURITY.md](../../SECURITY.md) |
| Inclure un durcissement complémentaire de la connexion entre l'agent et le serveur ? | Oui, dans la même évolution du protocole. Détail en accès restreint, selon [SECURITY.md](../../SECURITY.md) |

## Options écartées

| Option | Motif |
|---|---|
| La clé actuelle du serveur signe seule | Le vol des clés du serveur suffit à signer une fausse annonce ; la transition serait donc interdite dans les cas où l'on renouvelle |
| La clé actuelle **ou** la clé de secours | Aucune protection de plus contre ce vol : la clé volée suffit |
| La clé de secours seule | Un seul secret suffirait encore à désigner un nouveau serveur |
| Petite autorité de certification | Ajoute la validation X.509 et déplace le problème vers la clé de l'autorité |
| Épingler la clé publique du certificat | Ne renouvelle aucune clé |
| Garder l'ancien certificat en service après la bascule | Laisse l'ancienne clé acceptée |

## Conception

### Règle centrale

**Un poste n'accepte une transition, une annulation ou un changement de clé de secours que si le message porte à la
fois la signature de K₁ et celle de R₁.** Un poste qui n'a pas encore de clé de secours refuse toute transition.

### Déroulement

1. **Préparer.** `rmm-server identity prepare --reason incident|suspicion|operator-change` crée (P₂, K₂) dans
   `RMM_DATA_DIR/identity-next/`, vérifie que la clé TLS correspond au certificat, puis écrit une **demande** signée
   par K₁ et K₂.
2. **Signer hors ligne.** Le gardien contrôle la demande et la signe avec R₁, sur le poste hors ligne (voir
   « Signature hors ligne »).
3. **Importer.** `rmm-server identity import` vérifie toutes les signatures et que le contenu est, octet pour octet,
   celui de la demande.
4. **Sauvegarder.** L'archive du matériel contient les deux couples, jamais la partie privée de R.
5. **Annoncer.** Le serveur envoie l'annonce à chaque connexion acceptée. L'agent la vérifie, l'écrit, puis renvoie un
   accusé signé. Il accepte alors les deux couples.
6. **Suivre.** `rmm-server identity status` donne les machines prêtes, celles qui ne le sont pas et leur dernière
   connexion, et celles qui n'ont pas la clé de secours.
7. **Basculer.** `rmm-server identity switch`, serveur arrêté, met (P₂, K₂) en service. Les agents se reconnectent
   seuls (repli plafonné à 30 s).
8. **Promouvoir.** Après une poignée de main **complète** sur (P₂, K₂), l'agent oublie définitivement (P₁, K₁).

Avant la bascule, `identity cancel` prépare une annulation, qui suit le même chemin : signature de K₁, signature
hors ligne de R₁, import, annonce, accusé.

Avec un certificat **fourni** (`RMM_AGENT_TLS_CERT`), `prepare` reçoit le nouveau certificat et sa clé. L'exploitant
change ces deux chemins à la bascule ; le serveur refuse de démarrer s'ils désignent encore l'ancien.

Ces commandes n'existent que sur le serveur : ni l'API, ni la console, ni le MCP ne déclenchent une transition.
Elles sont écrites au journal de l'instance ([ADR 0011](0011-journal-d-audit-de-l-instance.md)).

### Annonce

Contenu signé, de taille fixe et sans ambiguïté de découpage ; le JSON ne fait que le transporter :

```text
D = SHA-256( "rmm-server-transition-v1"   libellé fixe
           ‖ génération                    u64, gros-boutiste
           ‖ type                         1 octet
           ‖ P₁ ‖ K₁ ‖ R₁                 32 + 32 + 32 octets : état auquel l'annonce s'applique
           ‖ P₂ ‖ K₂ ‖ R₂ )               32 + 32 + 32 octets : état suivant
```

| Type | État suivant | Signatures exigées sur D |
|---|---|---|
| 1. Transition | P₂ ≠ P₁, K₂ ≠ K₁ ; R₂ nouvelle ou inchangée | K₁, R₁, K₂, et R₂ si elle change |
| 2. Annulation | 96 octets nuls | K₁, R₁ |
| 3. Changement de la seule clé de secours | P₂ = P₁, K₂ = K₁, R₂ ≠ R₁ | K₁, R₁, R₂ |

Chaque signature Ed25519 porte sur `rôle ‖ 0x00 ‖ D`, avec un rôle propre à chacune : `server-transition-current`,
`recovery-transition-current`, `server-transition-next`, `recovery-transition-next`. K₂ et R₂ signent pour prouver que
leur clé privée existe.

- **Génération** : instant de préparation en secondes Unix, forcé au-dessus de la précédente. L'agent la compare à la
  dernière reçue, jamais à son horloge.
- **P₂ ≠ P₁ et K₂ ≠ K₁** pour une transition : les motifs retenus imposent de changer les deux, et le certificat vu
  désigne ainsi un seul couple. Le protocole refuse toute autre forme.
- **Ni R₁ ni R₂ ne peut être égale à K₁ ou K₂** : une même clé ne remplit jamais les deux rôles.
- **Motif** : incident, soupçon ou changement d'exploitant. Il est déclaré, contrôlé par l'outil hors ligne et
  journalisé ; il n'est pas signé et n'entre pas dans l'annonce. R change aussi au changement d'exploitant (l'outil
  l'exige), ou si elle a pu être exposée (au gardien d'en juger).

L'agent accepte une annonce seulement si **toutes** ces conditions sont vraies :

1. elle arrive dans une session dont la poignée de main est terminée ;
2. P₁ et K₁ sont ceux de cette session, et R₁ celle qu'il a enregistrée ;
3. toutes les signatures exigées sont valides (`verify_strict`), sans signature en trop ;
4. sa génération dépasse la dernière connue. La même annonce, reçue de nouveau, redonne seulement l'accusé.

Sinon il ne change rien, journalise le motif et répond par une erreur. Une seule annonce est gardée à la fois ; une
annulation efface l'annonce en attente et garde sa propre génération.

### Accusé

```text
Ed25519(clé de l'agent, "agent-transition-ack" ‖ 0x00 ‖ SHA-256( "rmm-transition-ack-v1" ‖ D ‖ clé publique de l'agent ))
```

Il part **après** l'écriture synchronisée sur le disque. Le serveur le vérifie et l'enregistre pour la machine,
dans une table qui porte `organization_id` et entre dans le test d'étanchéité C3. La même table retient la clé de
secours inscrite. Une machine dont l'agent n'annonce plus la fonction ne compte plus comme prête.

### Choix du couple à la connexion

| Certificat vu | Clé d'identité exigée | Suite |
|---|---|---|
| P₁ | K₁ seulement | Session normale |
| P₂, annonce enregistrée | K₂ seulement | Session, puis promotion |
| P₂ avec K₁, P₁ avec K₂ | — | Refus |
| Autre | — | Refus pendant TLS, comme aujourd'hui, puis lecture de l'annonce remise par le nouveau serveur (cas 1) |

Les connexions annexes (relais, téléchargements) n'acceptent que le certificat de la session de contrôle en
cours, pas les deux.

### Écriture sur le poste

Deux fichiers nouveaux dans le répertoire d'état protégé : `recovery.pub` et `server-transition.json`. `agent.toml` et
`server.pub` gardent leur rôle : un agent plus ancien réinstallé après la promotion fonctionne encore.

- La promotion commence par une seule écriture atomique qui marque l'annonce « promue ». **C'est le point de
  non-retour** : dès lors, seul (P₂, K₂) est accepté. Puis `server.pub`, `recovery.pub` et `agent.toml` sont mis à
  jour ; un arrêt entre deux écritures est repris au démarrage, avant toute connexion.
- Si l'écriture échoue, l'agent garde les deux couples et réessaie à la connexion suivante.
- Au démarrage, une annonce qui ne correspond plus à l'état du poste est écartée. Une réparation locale l'emporte donc
  toujours sur une annonce restée sur le disque.
- Un candidat de mise à jour en période d'essai ([ADR 0007](0007-auto-mise-a-jour.md)) lit l'annonce, mais n'écrit
  ni ne promeut rien.

### Bascule côté serveur

`switch` refuse de continuer :

- sans annonce importée et valide, signature de la clé de secours comprise ;
- sans sauvegarde déclarée (`record-backup`) postérieure à l'import ;
- s'il manque un fichier au nouveau couple, ou si le certificat et la clé ne vont pas ensemble ;
- s'il reste des machines actives non prêtes, sauf si l'exploitant en confirme le **nombre exact**.

Un marqueur écrit de façon atomique rend la bascule reprenable après une coupure. **Il n'y a pas de retour
arrière** : les agents promus refusent l'ancien couple. Une panne après la bascule se répare en restaurant le
**nouveau** couple.

### Réparation locale

`repin --pin <P> --server-key <K> --recovery-key <R>`, commande de l'agent réservée à l'administrateur du poste,
service arrêté : elle remplace les valeurs données et efface l'annonce. La machine garde son identité et n'a pas besoin
de jeton. Elle se lance sur place ou par un outil de déploiement indépendant (GPO). Ces valeurs sont publiques, mais
doivent venir d'une source sûre, la fiche du gardien : les remplacer détournerait le poste.

### Compatibilité

Les messages sont des variantes ajoutées, conditionnées à une nouvelle capacité annoncée par l'agent : la transition
seule ne change pas `PROTOCOL_VERSION`. L'effet du durcissement complémentaire sur la compatibilité reste à concevoir.
Le serveur est déployé d'abord, les agents ensuite. Un agent trop ancien ne reçoit rien, n'a pas de clé de secours et
figure parmi les machines non prêtes.

## Vie de la clé de secours

### Création

- Sur un **poste hors ligne**, jamais sur le serveur, avec un outil séparé, `rmm-recovery`, sans aucune fonction
  réseau. Son empreinte est vérifiée avant usage sur ce poste.
- `rmm-recovery init` tire la clé Ed25519 de l'aléa du système et donne la partie privée **sur sa sortie standard**,
  destinée à `age`, déjà utilisé pour les sauvegardes ([sauvegarde.md](../exploitation/sauvegarde.md)). La clé n'est
  jamais écrite en clair, ni passée en argument.
- Il produit aussi la partie publique et une **fiche à imprimer** : empreintes de R, P₁ et K₁, génération, date.

### Garde et copie

Communs aux deux modes :

- Deux copies chiffrées par phrase de passe, sur deux supports, en deux lieux. La phrase est gardée à part.
- **Jamais** sur le serveur, dans son volume, dans ses sauvegardes, dans un dépôt de code ou un gestionnaire de
  secrets accessible depuis le serveur. Aucune commande de `rmm-server` n'accepte une clé privée de secours.
- Lecture de contrôle des deux copies une fois par an et après chaque usage. Ce n'est pas un renouvellement.

L'exploitant choisit **qui** les détient. Le **gardien distinct** est proposé par défaut ; « une seule personne » reste
possible, sur choix explicite (`--custody single`) et avec un avertissement. Les deux
modes sont acceptés aussi dans le profil certifié, avec le même défaut :

| | Mode « gardien distinct » | Mode « une seule personne » |
|---|---|---|
| Qui | Le gardien détient les copies et la phrase ; il n'administre pas le serveur | L'administrateur du serveur détient aussi la clé de secours |
| Vol des clés du serveur, ou d'une sauvegarde | Aucune annonce possible | Idem, si la clé est restée hors ligne |
| Vol de la clé de secours seule | Aucune annonce possible | Idem |
| Administrateur malveillant ou contraint | Ne peut pas signer seul | **Peut signer seul une annonce valide** |
| Poste de travail ou accès de l'administrateur compromis | La clé de secours est chez quelqu'un d'autre | Les deux clés dépendent de la même personne : une seule attaque peut viser les deux |
| Demande piégée par un serveur compromis | Un second regard compare les empreintes | **Pas de second regard** : la personne contrôle sa propre demande |
| Départ conflictuel de l'administrateur | Il ne peut pas signer ; traité comme un vol des clés du serveur | Il peut avoir les deux clés : réparation locale de tout le parc |
| Personne indisponible | Les deux personnes sont nécessaires | Une seule absence bloque toute transition |

Le mode ne change **ni les messages, ni les signatures, ni l'agent** : les deux signatures sont exigées dans tous les
cas. C'est une organisation, que le produit ne peut pas vérifier. Il est donc seulement **déclaré** : choisi à la
création de la clé (l'outil affiche toujours le mode retenu, y compris par défaut), imprimé sur la fiche et écrit au journal de l'instance à l'inscription. Ce n'est pas une preuve.

Changer de mode :

- d'une seule personne vers un gardien distinct : nouvelle clé de secours (type 3), créée par le gardien. Transmettre
  l'ancienne ne suffit pas, la première personne peut en avoir gardé une copie ;
- d'un gardien distinct vers une seule personne : possible sans nouvelle clé, mais la protection perdue est définitive
  pour cette clé. La décision est consignée.

### Signature hors ligne

**Format échangé.** Deux petits fichiers JSON sur un support amovible dédié, sans aucun secret : la demande
(contenu, signatures de K₁ et K₂) et la réponse (même contenu, plus la signature de R₁, et celle de R₂ si elle change).
Taille plafonnée, champs inconnus refusés, valeurs de longueur fixe.

**Outil.** `age --decrypt … | rmm-recovery sign demande.json` lit la clé sur l'entrée standard. Il recalcule D
lui-même et ne signe jamais une empreinte fournie. Il refuse :

- un état actuel différent de celui de son registre local, tenu depuis la dernière signature ;
- une génération qui n'augmente pas ;
- une signature du serveur absente ou invalide ;
- un changement d'exploitant qui garde la même clé de secours ;
- une valeur nouvelle dont le gardien n'a pas recopié au moins 16 chiffres hexadécimaux.

**Vérification humaine.** L'outil affiche en clair le type, le motif déclaré, la date et chaque valeur, « inchangée »
ou « nouvelle ». Le gardien (ou la personne seule) compare l'état actuel à sa fiche, et l'état suivant aux valeurs lues **sur la machine qui a
créé le nouveau couple**, par un autre moyen que le support. Il recopie le début de chaque
valeur nouvelle pour confirmer.

**Ce que la signature ne détecte pas :** une demande fabriquée par un serveur déjà compromis paraît normale. Après un
incident ou un soupçon, le gardien ne signe donc qu'une demande préparée sur un hôte **reconstruit**. Cette règle
d'organisation porte une grande partie de la protection.

### Distribution aux postes

| Poste | Voie | Confiance |
|---|---|---|
| Nouveau | La partie publique est dans la configuration de l'installeur, à côté de l'épingle | La même que celle de l'épingle |
| Déjà installé | **Inscription** : un message envoyé dans la session établie | Le serveur seul, une seule fois |

L'inscription est signée par K₁ (`server-recovery-enroll`) et par R (`recovery-enroll`), sur
`SHA-256("rmm-recovery-enroll-v1" ‖ P₁ ‖ K₁ ‖ R)`. L'agent l'accepte **seulement s'il n'a encore aucune clé de
secours**, l'écrit, puis renvoie un accusé signé (`agent-recovery-ack`, sur
`SHA-256("rmm-recovery-ack-v1" ‖ empreinte signée de l'inscription ‖ clé publique de l'agent)`). Ensuite, seuls un message signé par K₁ **et** R₁ ou `repin` peuvent la
changer.

- L'inscription doit être faite **avant** tout incident : tant qu'un poste n'a pas de clé de secours, qui détient les
  clés du serveur peut lui inscrire la sienne.
- Un serveur compromis peut mentir sur les accusés. Le gardien compare donc la valeur affichée par une commande locale
  de l'agent, sur un échantillon de postes, à sa fiche.
- Après un soupçon, l'inscription est arrêtée. Un poste sans clé de secours se répare localement, et les installeurs
  produits pendant l'exposition sont écartés.
- Échantillon : au moins un poste par organisation et par type de système, contrôlé sur place. Un seul écart arrête
  l'inscription et ouvre un incident. Un échantillon juste réduit le doute, il ne prouve rien sur les autres postes.
- Un exploitant peut toujours inscrire la clé lui-même par `repin`, avec un outil de déploiement indépendant.

### Renouvellement, perte et vol

| Situation | Effet | Conduite |
|---|---|---|
| Changement d'exploitant ou de gardien | L'ancien peut avoir gardé une copie | Nouvelle clé, par une transition (type 1) ou seule (type 3) |
| Une copie perdue, l'autre disponible | La copie égarée est peut-être lue | Refaire deux copies ; si elle a pu être lue, traiter comme un vol |
| **Toutes les copies ou la phrase perdues** | Le parc fonctionne, mais plus aucune transition ni annulation | Nouvelle clé inscrite par `repin` sur chaque poste. **Pas de voie par le serveur seul** : elle annulerait la seconde signature |
| **Clé de secours volée, serveur sain** | Le voleur ne peut rien signer d'utile seul ; il ne reste qu'une protection | Changement de type 3 sans attendre ; suivre les postes qui ne l'ont pas reçu |
| **Clé de secours et clé d'identité du serveur volées** | Le voleur peut signer une annonce valide | Transition interdite : matériel entièrement neuf et `repin` sur chaque poste |

Un poste absent pendant un changement de type 3 garde l'ancienne clé de secours. Il ne suivra pas la transition
suivante et reste visible comme tel dans `identity status`.

## Cas 1 : poste absent pendant la bascule

| Situation du poste | Résultat |
|---|---|
| Annonce reçue avant de s'éteindre | Reprise automatique, sans limite de durée |
| Jamais connecté entre l'annonce et la bascule | Le nouveau serveur lui remet l'annonce signée : reprise automatique |
| Sans clé de secours, ou agent trop ancien | Bloqué, réparation locale |
| Absent pendant deux transitions, ou pendant un changement de clé de secours | Bloqué, réparation locale |
| Machine désactivée | Refusée, sans promotion, jusqu'à sa réactivation |
| Installeur téléchargé avant la bascule, lancé après | Refus au premier contact : télécharger un nouvel installeur |

Dans un changement d'exploitant serein, l'annonce dure au moins 30 jours, durée maximale d'un jeton d'enrôlement : la
remise par le nouveau serveur reste ainsi l'exception. Après un vol, on ne peut pas attendre autant et elle devient la
voie principale.

### Annonce remise par le nouveau serveur

Un poste qui voit un certificat inconnu, et qui possède une clé de secours :

1. ouvre une connexion séparée, qui n'envoie ni identité ni donnée du poste et ne sert qu'à lire un bloc public de
   taille plafonnée, puis la ferme ;
2. applique les conditions 2 à 4 de l'annonce à son propre état, et exige que P₂ soit l'empreinte du certificat vu ;
3. enregistre l'annonce, puis se connecte normalement avec (P₂, K₂) et promeut.

La sûreté vient des deux signatures, pas du canal : une annonce n'est pas secrète. En contrepartie, l'agent lit
quelques centaines d'octets venus d'un serveur non authentifié. Ce chemin doit rester séparé de la vérification TLS
normale, être limité en fréquence et avoir ses propres essais hostiles.

Ne garder que cette voie, sans annonce préalable, réduirait la surface. Mais une erreur n'apparaîtrait qu'après la
bascule, sur tout le parc : l'annonce préalable reste la voie normale quand l'ancienne clé est saine.

## Cas 2 : clés du serveur volées ou soupçonnées de l'être

**Le vol des clés du serveur ne suffit plus à signer une annonce. Il suffit toujours à se faire passer pour le serveur
auprès d'un poste non migré, si le voleur est sur son chemin réseau, et donc à lui donner des ordres sous un compte
privilégié.** La transition retire ce pouvoir poste par poste ; elle ne nettoie rien.

### Procédure

1. Arrêter le serveur, conserver les traces, arrêter toute inscription de clé de secours.
2. **Écarter toutes les anciennes sauvegardes du matériel.** Aucune ne remet un serveur en service normal.
3. Reconstruire le serveur sur un hôte sain et y créer P₂ et K₂, tous deux neufs. L'ancien matériel n'y est présent
   que pour l'étape 4, puis il en est effacé.
4. Signer avec K₁ sur l'hôte reconstruit, puis avec R₁ hors ligne.
5. **Désactiver les machines douteuses avant d'ouvrir l'écouteur des agents.**
6. Ouvrir le nouveau serveur sur (P₂, K₂) : les postes sains reçoivent l'annonce signée et migrent.
7. Traiter les postes douteux un par un, puis les réactiver ou les retirer.
8. Suivre jusqu'au dernier poste : migré, réparé, ou retiré.

La signature de K₁ étant exigée, **l'ancienne clé sert forcément une dernière fois, pour signer**. L'ancien couple n'est
jamais remis en service : le nouveau serveur remet lui-même l'annonce. `switch` accepte alors l'absence d'accusés, sur
confirmation du nombre exact de postes non prêts. Le voleur garde son pouvoir sur chaque poste jusqu'à sa migration.

### Tri des postes

| Poste | Critère | Conduite |
|---|---|---|
| Joignable et non atteint | Clé de secours déjà inscrite, **et** aucun contact possible avec le voleur pendant l'exposition | Transition automatique |
| Douteux | Connecté pendant que le serveur lui-même était compromis ; ou réseau que le voleur a pu intercepter ; ou trace anormale sur le poste | Traitement individuel : examen, puis remise à neuf ou `repin`, et nouvelle identité d'agent. **Machine désactivée** d'ici là |
| Sans clé de secours, ou agent trop ancien | — | Réparation locale, après le même examen |

- **« Non atteint » ne se prouve pas.** Le journal d'un serveur compromis n'est pas une preuve, et une session ouverte
  par le voleur n'y figure pas. En l'absence d'élément, le poste est douteux.
- Le vol d'une copie du matériel (sauvegarde, volume) laisse en général beaucoup de postes non atteints. **Si le
  serveur lui-même a été compromis, tout poste connecté pendant l'exposition est douteux**, et la transition
  automatique aide peu.
- **Désactiver** empêche un poste douteux de rejoindre le nouveau serveur sans examen. On perd son administration à
  distance d'ici là. Cela ne le protège pas du voleur, qui n'a pas besoin de notre serveur : l'isoler du réseau reste
  une décision de l'exploitant.
- La désactivation en lot, possible avant l'ouverture de l'écouteur des agents, est à prévoir dans l'outillage.
- La transition d'un poste douteux n'en fait pas un poste sain : l'attaquant peut y avoir changé la clé de secours.

### Autres situations

| Matériel touché | Conduite |
|---|---|
| Une seule clé du serveur | Même procédure : les deux clés sont dans le même volume et la même archive |
| Clés du serveur **perdues**, sans fuite | Restaurer la sauvegarde. Sans sauvegarde, K₁ ne peut plus signer : réparation locale |
| Couple suivant, avant la bascule, serveur sain | Annulation signée par K₁ et R₁, puis nouvelle préparation. Un poste qui a accepté l'annonce sans recevoir l'annulation reste exposé |
| Couple suivant, après la bascule | C'est le couple actuel : même procédure, avec une nouvelle transition |
| Clé d'un agent | Désactiver ou retirer la machine, puis réenrôler |

**Changement d'exploitant.** Si l'ancien est coopératif, il participe à la transition, qui remplace P, K **et** R et
rend ses copies inutiles pour les postes migrés. S'il ne l'est pas, tout dépend de ce qu'il détient : les clés du
serveur seules, c'est la procédure de vol ci-dessus ; les deux clés signataires, toujours à supposer en mode « une seule
personne », c'est la réparation locale de tout le parc.

**Risque résiduel :** aucun mécanisme côté serveur ne révoque l'ancien couple sur un poste non migré. Seuls sa
migration, sa réparation ou son arrêt mettent fin au risque.

## Analyse cryptographique

Raisonnement sur la conception, sans preuve formelle ni avis d'un CESTI. Il porte **sur la transition** ; l'analyse
de la poignée de main existante reste une pièce à joindre (document 04).

**Primitives.** Ed25519 avec vérification stricte, SHA-256 et TLS 1.3 : celles du produit actuel. Le chiffrement de la
clé de secours au repos relève d'`age`, hors du produit.

**Hypothèses.** H1 : Ed25519 est infalsifiable et SHA-256 résiste aux collisions. H2 : le premier couple a été remis à
l'installeur par une voie sûre. **H3 : K₁ et R₁ ne sont pas toutes deux connues de l'attaquant.** H4 : la clé de secours
a été inscrite avant l'exposition des clés du serveur. H5 : le gardien ne signe qu'une demande venant d'un hôte sain.
H6 : l'administrateur local et SYSTEM sont de confiance, et le poste n'a pas été atteint. H7 : le disque respecte les
écritures synchronisées.

| Propriété visée | Ce qui l'assure | Limite |
|---|---|---|
| Authenticité : ni le serveur ni la clé de secours ne décident seuls | Signatures de K₁ **et** R₁, clés forcément distinctes | H3, H4, H5 |
| Possession : le suivant existe et accepte ce rôle | Signatures de K₂ et de R₂ ; clé TLS vérifiée à la préparation, puis par TLS | L'agent ne vérifie la clé TLS suivante qu'à la connexion |
| Contexte : une annonce ne vaut que pour un état | P₁, K₁ et R₁ sont dans le contenu signé | — |
| Fraîcheur : une annonce remplacée ne revient pas | Génération strictement croissante, gardée après la promotion | Un poste qui n'a pas vu l'annulation accepte encore l'annonce annulée |
| Séparation des usages : une signature ne sert pas ailleurs | Rôles et libellés distincts ; `server` et `agent`, suivis d'un octet nul, ne sont pas des préfixes des nouveaux rôles | Tout futur usage de ces clés doit avoir son propre rôle |
| Pas de mélange de couples | Clé d'identité imposée par le certificat vu, P₂ ≠ P₁ | — |
| Pas de retour à l'ancien couple | Marque « promue » écrite avant toute autre modification | Vaut pour un poste promu seulement |
| Accusé fiable | Signature de l'agent sur D, après écriture | Prouve un état passé : un poste restauré depuis une image antérieure peut l'avoir perdu |

**Ce que gagne un attaquant.**

| Attaquant | Effet |
|---|---|
| Réseau, sans clé | Peut empêcher l'annonce ou l'accusé d'arriver, pas les fabriquer |
| Rejoue une ancienne annonce | Refus : état ou génération différents. Au pire, un poste en retard rejoint l'état que les deux clés avaient signé ; si ce couple a été volé depuis, le poste est exposé |
| Opérateur ou administrateur de la console | Aucune commande de transition. Celui qui peut déjà exécuter un script SYSTEM peut modifier le poste, comme aujourd'hui |
| Agent malveillant | Ne peut fausser que ses propres accusés |
| Détient la clé de secours seule | Ne peut ni signer une annonce complète, ni se faire passer pour le serveur |
| Détient les clés du serveur seules | Ne peut pas signer d'annonce. Peut usurper le serveur auprès des postes non migrés qu'il atteint, et y modifier l'état par des ordres privilégiés ; peut inscrire sa clé sur un poste qui n'en a pas |
| Contrôle le serveur et trompe le gardien | Obtient une annonce valide. Seule la règle de l'hôte reconstruit l'empêche ; en mode « une seule personne », sans second regard |
| Administrateur du serveur malveillant ou contraint | Gardien distinct : comme le détenteur des clés du serveur seules. Une seule personne : comme le détenteur des deux clés |
| Détient les deux clés signataires | Peut désigner son propre serveur : aucune protection automatique |

**Surface ajoutée :** l'annonce, l'inscription et leurs accusés, deux fichiers sur le poste, les commandes locales du
serveur, une commande de l'agent, une table, l'outil hors ligne, et la lecture d'un fichier sur support amovible des
deux côtés. S'y ajoute la lecture, par l'agent, d'un bloc venu d'un serveur pas encore authentifié.

### Ce que le dossier CSPN peut revendiquer

Rien avant que le code existe et que les essais soient faits. Ensuite :

| Propriété | Gardien distinct | Une seule personne |
|---|---|---|
| Les clés du serveur seules, ou la clé de secours seule, ne permettent pas de désigner un nouveau serveur | Oui, fonction du produit | Oui, fonction du produit |
| La clé privée de secours n'est jamais demandée, reçue ni sauvegardée par le serveur | Oui, fonction du produit | Oui, fonction du produit |
| La clé de secours est restée hors ligne et secrète | Hypothèse d'exploitation | Hypothèse d'exploitation |
| Aucune personne seule ne peut changer l'identité du serveur | Seulement comme **hypothèse d'organisation** : le produit ne vérifie pas que les deux personnes sont distinctes | **Non** |
| Une demande piégée est vue par un second regard | Hypothèse d'organisation | **Non** |
| Résistance à l'administrateur de l'hôte | Non revendiquée | Non revendiquée |

La [cible de sécurité](../certification/cspn/02-cible-de-securite.md) tient déjà l'administrateur de l'hôte pour une
personne de confiance (hypothèses H-01 et H-08). Le mode « une seule personne » ne la contredit donc pas, mais tout
repose alors sur cette confiance. Le profil certifié accepte **les deux modes** : le dossier ne revendiquera
donc comme fonctions de sécurité que les propriétés vraies dans les deux colonnes, et ne présentera pas la double
signature comme une double validation humaine. L'avis du CESTI reste à recueillir.

## Essais à prévoir

Écrits pour les étapes 1 et 2 : lignes « Protocole », « Double signature » et « Outil hors ligne ». Les autres restent à
écrire. Exercices sur environnement isolé, avec du matériel de test.

| Niveau | À démontrer |
|---|---|
| Protocole | Vecteurs fixes pour les trois types, l'inscription et les accusés ; chaque champ modifié invalide la signature ; signature d'un rôle refusée dans un autre |
| Double signature | Refus, pour **chaque** type, si la signature de K₁ ou celle de R₁ manque, est fausse ou est en double ; refus si R est égale à K₁ ou K₂ |
| Clé de secours | Contrôle d'échantillon détectant une clé inscrite différente ; inscription refusée si une clé existe déjà ; type 3 ; poste resté sur l'ancienne clé ; perte puis `repin` |
| Outil hors ligne | Demande modifiée, tronquée, trop grosse, d'un autre serveur, de génération ancienne ou au motif incohérent refusée ; aucune clé privée dans les fichiers, arguments ou messages ; aucun accès réseau |
| Agent | Refus : mauvais état, génération ancienne, avant la fin de la poignée de main ; aucune écriture lors d'un refus ; couples croisés refusés ; relais et téléchargements limités au certificat de la session |
| Agent, coupures | Arrêt provoqué avant et après **chaque** écriture ; disque plein ; fichier tronqué ; reprise sans blocage ni retour à l'ancien couple |
| Passerelle et base | Transition complète avec un vrai agent ; accusé faux ou d'une autre machine refusé ; agent ancien non sollicité ; étanchéité C3 ; annulation puis nouvelle préparation |
| Serveur | `import` refusé si le contenu diffère de la demande ; `switch` refusé sans annonce complète, sans sauvegarde ou avec un nombre d'absents inexact ; reprise après coupure |
| Sauvegarde | Clé privée de secours absente de toute archive ; restauration avant, pendant et après la bascule |
| Cas 1 | Retour après la bascule avec et sans annonce ; deux transitions manquées ; `repin` sans jeton, même machine |
| Cas 2 | Exercice complet : clés du serveur volées, fausse annonce signée par elles seules refusée, serveur reconstruit, ancien couple jamais remis en service, postes sains migrés, machines désactivées refusées et non promues, ancien serveur refusé ensuite ; même exercice avec les deux clés volées |
| Annonce remise par le nouveau serveur | Bloc hostile, trop gros, lent ou interrompu ; certificat différent de P₂ ; aucune donnée du poste envoyée ; vérification TLS normale inchangée |
| Cérémonie | Signature menée par une personne qui n'a pas écrit l'outil, avec une demande piégée parmi les bonnes ; dans les **deux modes**, puis passage de l'un à l'autre |
| Windows x86_64 réel | DPAPI, droits du répertoire, service, mise à jour de l'agent pendant l'annonce, coupure d'alimentation, `repin` par GPO, durées mesurées |
| Parc | Plusieurs dizaines d'agents : reconnexion après la bascule, exactitude des listes |

Les tests de caractérisation de l'issue #70 restent valables pour un agent **sans** clé de secours : il
refuse tout changement, comme aujourd'hui.

## Conséquences

- Un secret critique de plus à garder, avec une cérémonie : sans clé de secours disponible, pas de transition.
- Le guide doit présenter d'abord le gardien distinct, décrire les deux modes de garde et dire clairement ce que perd le mode « une seule personne ».
- Le mécanisme ne protège un poste qu'à partir de l'inscription de la clé de secours : elle est à livrer en premier.
- L'archive du matériel, limitée aujourd'hui à trois fichiers, doit accueillir `identity-next/` ; sauvegarde,
  restauration et leurs tests sont à adapter.
- `serveur.md`, `sauvegarde.md` et le guide d'installation sont à compléter : cérémonie, transition, réparation.
- Pendant l'annonce, le serveur détient deux couples : la fuite du volume expose aussi le suivant.
- Un nouveau binaire, `rmm-recovery`, est à construire, distribuer avec son empreinte et ajouter à la nomenclature.
- Le protocole et l'agent changent : la version évaluée doit être gelée après cette évolution.

### Découpage

Chaque étape s'intègre séparément. Le serveur est toujours déployé avant les agents.

| Étape | Contenu | Agents déjà installés |
|---|---|---|
| 1. Protocole | `rmm_protocol::transition` : contenus signés, vérifications, vecteurs de test. Aucun message envoyé | Aucun effet |
| 2. Outil hors ligne | `rmm-recovery` : création, contrôle des copies, affichage, signature | Aucun effet |
| 3. Clé de secours | Agent : `recovery.pub`, accusé, affichage local, `repin`. Serveur : commandes, table, test C3, inscription | Un agent sans la capacité ne reçoit rien |
| 4. Transition, agent | Vérification, état sur disque, choix du couple, promotion, annulation | Mise à jour nécessaire |
| 5. Transition, serveur | Préparation, import, annonce, suivi, bascule, annulation | Comptés « non prêts » |
| 6. Remise par le nouveau serveur | Lecture du bloc, désactivation en lot avant ouverture | Mise à jour nécessaire |
| 7. Sauvegarde et guides | Archive, restauration, cérémonie, réparation | — |
| 8. Exercices | Windows x86_64 réel et vol simulé, puis dossier CSPN | — |

L'étape 3 est à déployer tôt : un poste n'est protégé qu'une fois sa clé de secours inscrite. Les deux garde-fous et
le durcissement complémentaire s'ajoutent à ce découpage ; leur conception et leurs essais sont suivis en accès
restreint.

## Limites de cette conception

- En mode « une seule personne », elle ne protège pas de cette personne, ni de ce qui la compromet entièrement.
- Elle ne protège ni du vol des deux clés signataires, ni d'un gardien trompé, ni d'un administrateur local
  malveillant.
- Elle n'efface pas ce qu'un voleur a fait sur un poste, et ne prouve pas qu'un poste est sain.
- Un poste sans clé de secours, trop ancien ou absent pendant deux changements exige une intervention.
- Ni modèle formel ni relecture cryptographique externe n'ont été faits.
- Aucune transition n'a été essayée de bout en bout : au-delà des étapes 1 et 2, ce document décrit une cible.
