# Recette du lot 0 — VM Windows 11 ARM64

- **Date** : 2026-11-27
- **Poste** : VM QEMU/HVF sur Apple M5, Windows 11 Pro ARM64 build 26300.9457, 4 vCPU, 6 Go
- **Serveur** : pile `deploy/compose` en mode local (images du run `r_2c9mcxuouxo559l3`, commit `a83927c`)
- **Agent** : `rmm-agent.exe` aarch64, **non signé**, CRT statique (run `r_lwwis2c1p2vkgke0`)
- **Chemin de l'agent** : Caddy (SNI `agents.rmm.localhost`, passage TCP) puis TLS 1.3 épinglé vers `rmm-server`

> Réserve : c'est une VM **ARM**. Elle valide `aarch64-pc-windows-msvc`, pas la cible n°1
> `x86_64-pc-windows-msvc`. Les critères sont à rejouer sur une machine x86_64 réelle.

## Critères d'acceptation (CDC §6.2, lot 0)

| # | Critère | Résultat |
|---|---|---|
| 1 | `.exe` non signé installé, visible en < 30 s | **OK** — en ligne 1 s après `install`. Inventaire : Windows 11 Pro 26H2, build 26300.9457, aarch64, WORKGROUP |
| 2 | Redémarrage de la VM : reconnexion seule en < 60 s | **OK** — en ligne 15 s après l'ordre `Restart-Computer` |
| 3 | `Get-Process \| Select-Object -First 5` : sortie et code de retour | **OK** — en `SYSTEM`, code 0, 941 ms. Accents et code 4 restitués intacts |
| 4 | 50 derniers événements *System*, filtrables par niveau, paginés | **OK** — 50 enregistrements, messages formatés en français, curseur, filtre `error,warning` ; *Security* lisible en `SYSTEM` |
| 5 | Question `EvtQuery` tranchée par écrit | **OK** — `docs/adr/0001-*`, confirmée à l'exécution |
| 6 | Jeton Better Auth tranché par un test réel | **OK** — `docs/adr/0002-*` ; chaîne console → JWKS → API Rust vérifiée dans la pile |
| 7 | Survie à la coupure brutale du serveur | **OK** — `kill -9` de `rmm-server` 20 s, agent en ligne 3 s après le redémarrage |
| 8 | Temps de compilation complète mesuré | **OK** — agent Windows 25-26 s par cible (`docs/exploitation/binaires-agent.md`), serveur 61 s amd64 / 67 s arm64 (images) |

## Vérifications complémentaires

- Lot 2 critère 3 : annulation d'un script qui a lancé `ping.exe` → processus enfant tué (1 → 0), statut `cancelled`.
- Lot 3 critère 2 : « erreurs des dernières 24 h » sur *System* en 0,05 s (exigé < 5 s).
- Service : `LocalSystem`, `AUTO_START`, relance 5/30/60 s ; relance par le SCM après arrêt forcé constatée.
- ACL de `C:\ProgramData\rmm` : SYSTEM et Administrateurs seulement ; clé DPAPI illisible depuis une session administrateur.
- D5 : `docs/adr/0005-gestionnaire-de-paquets-windows.md`.

## Défauts trouvés

| Défaut | Suite |
|---|---|
| `rmm-agent.exe` dépendait de `VCRUNTIME140.dll`, absente d'un Windows vierge (`0xC0000135`) | Corrigé : CRT statique et contrôle des imports dans la construction (`681b2f8`) |
| `uninstall` lancé depuis le binaire installé laisse ce binaire en place | À corriger (suppression différée) |
| La console écrit son audit dans son journal au lieu de `rmm.audit_log` si elle démarre avant les migrations Rust | À corriger (détection non figée au démarrage) |

## Non vérifié

- Contexte `LoggedOnUser` (aucune session interactive ouverte pendant la recette).
- Écrans de la console avec ces données (les critères ont été vérifiés par l'API de la console).
- Cible x86_64.
