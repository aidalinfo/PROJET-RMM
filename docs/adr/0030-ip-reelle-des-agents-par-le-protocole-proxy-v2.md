# ADR 0030 — Adresse réelle des agents derrière un proxy en passage TCP (protocole PROXY v2)

- **Statut :** acceptée
- **Date :** 7 décembre 2026
- **Tâche Sève :** `t_mxdd40kr345t` (issue #33)
- **Points du CDC :** §7.6 (deux écouteurs, proxy devant l'écouteur agents), S3 (certificat épinglé,
  pas de terminaison TLS au proxy), S8 (journalisation, IP source de l'audit)

## Contexte

L'agent épingle le certificat de l'écouteur agents : un proxy placé devant (Caddy layer4 dans
`docker compose`, Traefik sur le cluster) relaie le TLS **en passage TCP**, sans le déchiffrer. La
passerelle ne voit donc que l'adresse du proxy : `machine.enroll`, `agent.connect`, les journaux et la
jambe agent du relais portaient tous l'adresse de Caddy, et aucune limite par adresse source n'était
possible. `X-Forwarded-For` n'existe pas à ce niveau (pas de HTTP en clair).

## Options

1. **Ne rien faire** et documenter que l'adresse est celle du proxy. Écarté : l'audit perd une donnée
   de sécurité (d'où vient un enrôlement).
2. **Terminer le TLS au proxy** et ajouter `X-Forwarded-For`. Écarté : casse l'épinglage (S3).
3. **Protocole PROXY v2 (retenu, décision du commanditaire).** Le proxy écrit, avant les octets TLS, un
   en-tête binaire qui porte l'adresse source d'origine ; Caddy layer4 (`proxy_protocol v2`) et Traefik
   (`proxyProtocol`, version 2) savent l'envoyer.

## Décision

- **Qui est cru.** L'en-tête n'est lu que si le pair TCP est un proxy déclaré de confiance : la même
  liste que le plan opérateur, `RMM_TRUSTED_PROXIES` (dans `docker compose`, l'adresse fixe de Caddy).
  Un pair hors liste n'est jamais lu : son adresse est celle de la connexion, et un en-tête qu'il
  enverrait précède le `ClientHello`, donc le TLS échoue. Personne d'autre ne peut forger l'adresse.
- **Échec fermé.** Un pair de confiance qui n'envoie pas d'en-tête PROXY v2 valable est **refusé**
  (métrique `rmm_agent_handshakes_total{result="failed",reason="proxy_protocol"}`, journal `warn`). On
  ne devine pas l'adresse de l'agent, et un proxy mal configuré se voit tout de suite au lieu d'inscrire
  en silence sa propre adresse dans l'audit.
- **Ce qui est lu.** Analyseur écrit pour le projet (`crates/server-gateway/src/proxy_protocol.rs`,
  d'après la spécification de HAProxy, sans code repris) : signature de 12 octets, version 2, commande
  `LOCAL` ou `PROXY`, familles `TCP4` et `TCP6` (adresse source), `UNSPEC` et `UNIX` (l'adresse du pair
  vaut, comme pour `LOCAL`) ; transport datagramme, famille ou version inconnues refusés. Bloc
  d'adresses de 512 octets au plus ; les TLV sont lus puis ignorés. Seul l'en-tête est consommé :
  16 octets, puis exactement la longueur annoncée ; le TLS suit intact. La lecture tient dans le délai
  d'une étape de pair anonyme et compte dans son budget de lecture (#3).
- **Où l'adresse sert.** L'adresse résolue remplace celle du pair TCP partout : journaux de la
  passerelle, audit (`machine.enroll`, `agent.connect`, événements de session), jambe agent du relais,
  téléchargements du plan agent.
- **Le protocole PROXY v1 (texte)** n'est pas accepté : Caddy et Traefik savent envoyer la v2.

## Test réel

- `crates/server-gateway/src/proxy_protocol.rs` (tests unitaires) : TCP4, TCP6, IPv4 transportée en
  IPv6, TLV ignorés, `LOCAL`/`UNSPEC`/`UNIX`, signature fausse (ClientHello, v1 texte), version,
  commande et famille inconnues, en-tête tronqué, longueur au-delà du plafond, lecture qui ne consomme
  que l'en-tête.
- `crates/server-gateway/tests/proxy_protocol.rs` (job `rust-db`) : à travers un relais TCP qui écrit
  l'en-tête comme Caddy, `machine.enroll` porte l'adresse de l'en-tête ; un pair de confiance sans
  en-tête, ou avec un en-tête v1, est refusé ; un pair hors confiance garde son adresse et son en-tête
  n'est pas lu.
- `deploy/compose/caddy/test-proxy.sh` (cible `check` de l'image Caddy) : le faux rmm-server n'accepte
  que les connexions qui commencent par la signature PROXY v2 ; le passage TCP de `agents.<domaine>`
  aboutit, la connexion directe sans en-tête échoue.

## Conséquences

- **Mise à jour d'un déploiement existant : serveur et proxy ensemble.** Une fois rmm-server à jour,
  tout proxy listé dans `RMM_TRUSTED_PROXIES` qui relaie l'écouteur agents **doit** envoyer l'en-tête,
  sinon tous les agents qui passent par lui sont refusés. `docker compose` : le Caddyfile livré
  l'envoie. Cluster Kubernetes : activer `proxyProtocol` (version 2) sur le service TCP de Traefik qui
  relaie l'écouteur agents **avant** de déployer la nouvelle image, ou retirer l'adresse de Traefik de
  `RMM_TRUSTED_PROXIES` si ce même Traefik ne sert pas aussi `X-Forwarded-For` au plan opérateur.
- Un agent qui atteint l'écouteur agents **directement** (port 8443 publié en mode local) ne vient pas de
  l'adresse du proxy : rien ne change pour lui.
- Les tests de bout en bout de `crates/server` qui simulent le proxy du plan opérateur le font depuis
  127.0.0.2 : les agents simulés se connectent depuis 127.0.0.1, qui ne doit pas être de confiance.
- Une limite de connexions par adresse source devient possible (non faite ici).
