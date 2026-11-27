# Recette sécurité E6 — répertoire ProgramData de l'agent Windows

> **E6 désigne ici le constat E6 de la revue de code de fin de lot** (revue de `90e5ceb`) : l'agent
> Windows faisait confiance à un répertoire `C:\ProgramData\rmm` déjà présent. Ce n'est **pas** l'exigence
> E6 du CDC §7.3 (montée de version sans interruption), dont la recette est dans
> [`sauvegarde-b3.md`](sauvegarde-b3.md).

- **Date** : 2026-11-27
- **Correctif éprouvé** : `9798be2` — `fix(agent-windows): ne jamais faire confiance à un répertoire
  ProgramData préexistant` (validation ou reprise des répertoires privés de l'agent : propriétaire,
  points d'analyse, temporaires sûrs)
- **Poste** : VM Windows 11 Pro ARM64 build 26300, sous QEMU (HVF) sur Mac M5
- **Agent** : `rmm-agent.exe` aarch64 construit depuis `9798be2`, non signé

> Réserve : VM **ARM** ; à rejouer sur une machine x86_64 réelle.

## Résultats

| Situation préparée avant `install` | Attendu | Résultat |
|---|---|---|
| `C:\ProgramData\rmm` existe et **appartient à un compte standard** (non administrateur) | installation refusée, rien écrit | **OK** — installation **refusée**, **rien écrit** |
| `C:\ProgramData\rmm` est une **jonction** vers un autre dossier | installation refusée, rien écrit dans la cible | **OK** — refusée (« point d'analyse »), **rien écrit dans la cible** de la jonction |
| Aucun répertoire préexistant : installation propre | propriétaire et DACL restreints | **OK** — propriétaire **`BUILTIN\Administrateurs`**, DACL limitée à **SYSTEM** et **Administrateurs** (`SY` + `BA`) |

Après ces essais, la VM a été réenrôlée : machine `1d6282bd-4ab4-41a1-854c-dceefb5cae38` dans la pile
locale.

## Non vérifié

- Situations de course (répertoire remplacé entre le contrôle et l'écriture) : non essayées sur la VM.
- Cible x86_64.
