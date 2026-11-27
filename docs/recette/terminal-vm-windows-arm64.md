# Recette du terminal interactif (lot 2) — ConPTY en SYSTEM, VM Windows 11 ARM64

- **Date** : 2026-11-27 (matin)
- **Poste** : VM Windows 11 Pro ARM64 build 26300, sous QEMU (HVF) sur Mac M5
- **Serveur** : pile `deploy/compose` en mode local (relais du terminal)
- **Agent** : `rmm-agent.exe` aarch64, non signé ; commit non consigné par l'orchestrateur pour cet
  essai (le terminal par pseudo-console est entré par `6c1e192`)
- **Client** : [`tools/recette/term.mjs`](../../tools/recette/README.md#termmjs--terminal-interactif)
  (session 100×30, shell PowerShell, contexte `system`)

> Réserve : VM **ARM** ; à rejouer sur une machine x86_64 réelle.

## Résultats

C'est la **première exécution réelle** de la pseudo-console (ConPTY) de l'agent : jusque-là elle n'était
couverte que par les tests automatisés.

| Vérification | Résultat |
|---|---|
| `whoami` dans une session ouverte en contexte `SYSTEM` | **OK** — la commande s'exécute en `SYSTEM` |
| Commande qui demande une saisie (`Read-Host`) et réponse envoyée depuis le client (CDC lot 2, critère 2) | **OK** |
| Largeur de la pseudo-console | **OK** — 100 colonnes, celles demandées à l'ouverture |
| `exit 7` | **OK** — fin de session avec le code de retour 7 restitué |

## Non vérifié

- Contexte **`LoggedOnUser`** (utilisateur connecté), ni en exécution ponctuelle ni en terminal : aucune
  session interactive ouverte pendant les essais.
- Redimensionnement en cours de session, écran de la console (essai mené par le client de recette).
- Cible x86_64.
