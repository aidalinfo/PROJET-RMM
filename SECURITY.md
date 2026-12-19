# Politique de sécurité

PALMI donne un accès à distance aux machines d'un parc : son agent tourne avec les droits les plus
élevés du système. Une vulnérabilité peut donc avoir des conséquences graves chez ceux qui l'exploitent.
Merci de nous la signaler de façon responsable.

## Signaler une vulnérabilité

**N'ouvrez pas d'issue publique.** Utilisez le signalement privé de GitHub : onglet
**Security** du dépôt, puis **Report a vulnerability**
(<https://github.com/aidalinfo/PROJET-RMM/security/advisories/new>), ou écrivez à
<hello@pulsemyit.fr>.

Indiquez si possible :

- le composant touché (agent et système, passerelle, relais, API, console) et la version ;
- les étapes pour reproduire, ou une preuve de concept ;
- l'impact que vous avez constaté ou que vous envisagez.

## Ce à quoi vous pouvez vous attendre

- Un accusé de réception sous 5 jours ouvrés.
- Un échange sur l'analyse et le correctif, dans le fil privé du signalement.
- Une publication coordonnée : l'avis de sécurité paraît avec la version corrigée, et vous y êtes
  crédité si vous le souhaitez.

## Versions prises en charge

Le projet est en `0.x` : seule la dernière version publiée reçoit les correctifs de sécurité. Mettez à
jour le serveur d'abord, puis les agents (voir
[`docs/exploitation/release.md`](docs/exploitation/release.md)).

## Périmètre

Sont concernés le code de ce dépôt et les images et binaires publiés depuis lui. Les instances
hébergées par des tiers relèvent de leur exploitant.

Les versions prises en charge et le canal privé de signalement figurent ci-dessus. L'exploitant reste responsable de surveiller les avis publiés et d'évaluer puis déployer les mesures adaptées à son instance. Les modalités de support annoncées ici ne modifient pas les obligations légales applicables.

> **English**
>
> The supported versions and the private reporting channel are given above. The operator remains responsible for monitoring published advisories and for assessing, then deploying, the measures suited to their instance. The support arrangements announced here do not change the applicable legal obligations.
