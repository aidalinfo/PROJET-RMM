# Contribuer à PROJET-RMM

Merci de l'intérêt que vous portez au projet. Ce document dit ce qu'on attend d'une contribution ; les
conventions détaillées sont dans [`CLAUDE.md`](CLAUDE.md) et la spécification dans
[`docs/CDC.md`](docs/CDC.md), qui fait foi.

## Avant d'écrire du code

- **Ouvrez une issue** pour tout changement qui dépasse un correctif évident : on s'accorde sur le
  besoin et l'approche avant le code.
- **Les non-objectifs du cahier des charges (§2.2, N1 à N10) sont refusés par défaut** : pas de
  ticketing, de CMDB, de supervision, d'Intel AMT, de moteur de script dans l'agent, d'application de
  bureau pour le technicien… Une proposition qui en rouvre un se discute dans une issue, elle ne se
  glisse pas dans une pull request.
- **Pas de code transposé depuis MeshCentral ni RustDesk** (CDC §4.2). On les étudie, on n'en dérive
  pas : un mécanisme étudié se documente dans [`docs/reference/`](docs/reference/) avec ses sources
  `fichier:ligne`, puis on écrit notre propre code. Plus largement, ne proposez que du code que vous
  avez le droit de publier sous AGPL-3.0.
- **Une décision structurante = un ADR** dans [`docs/adr/`](docs/adr/) (contexte, options, test réel,
  décision).

## Règles de code

- **Tests obligatoires** avec chaque changement de comportement.
- **Cloisonnement multi-organisations** (CDC §7.5) : toute requête porte une organisation, le filtrage
  est dans la couche d'accès aux données, et toute nouvelle ressource est ajoutée au test d'étanchéité
  C3.
- Rust : pas de `unwrap()` hors tests, pas de `let _ =` sur un `Result` (lints du workspace).
- Aucun secret dans le code ni en argument de ligne de commande.
- Console : toute chaîne affichée passe par l'i18n, en français et en anglais.
- Commentaires et documentation en français ; identifiants de code en anglais.

## Commits et pull requests

- Messages au format [Conventional Commits](https://www.conventionalcommits.org/fr/), en français :
  `feat(agent): …`, `fix(console): …`, `docs: …`. Un changement incompatible porte `!` ou
  `BREAKING CHANGE` : il détermine le numéro de version (voir
  [`docs/exploitation/release.md`](docs/exploitation/release.md)).
- Une pull request = un sujet. Décrivez ce qui change, pourquoi, et comment c'est testé.
- La CI vérifie le formatage, clippy (y compris pour la cible Windows), les tests Rust et les
  vérifications de types et tests TypeScript ([`docs/exploitation/ci.md`](docs/exploitation/ci.md)).

## Licence des contributions

Le projet est distribué sous [GNU AGPL-3.0](LICENSE). En proposant une contribution, vous acceptez
qu'elle soit distribuée sous cette même licence. Les ressources tierces que vous ajoutez (polices,
bibliothèques vendorisées, code emprunté) sont attribuées dans [`NOTICE`](NOTICE) avec leur licence.

## Signaler une vulnérabilité

Pas dans une issue publique : voir [`SECURITY.md`](SECURITY.md).

## Conduite

Les échanges sur le projet suivent le [code de conduite](CODE_OF_CONDUCT.md).
