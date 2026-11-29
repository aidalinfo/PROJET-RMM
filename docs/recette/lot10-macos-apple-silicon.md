# Recette de l'agent macOS (lot 10, phase 1) — MacBook Air M5, macOS 27.2.1

- **Date** : 2026-11-29 (après-midi)
- **Poste** : MacBook Air (Mac17,4), Apple M5, 10 cœurs, 16 Go, macOS 27.2.1 (26B131), poste du
  développeur (Apple Silicon), utilisateur de la console connecté
- **Serveur** : pile `deploy/compose` en mode local sur le même Mac (`rmm-*:d0ef5183ab0e`), écouteur
  `wss://agents.rmm.localhost/agent`, empreinte épinglée
- **Agent** : archive `rmm-agent-macos-0.1.0.tar.gz` du workflow `agent-macos` sur `de29096` (run
  `r_w7en8t3sd2bjht1s`), puis binaire universel de `3982457` (run `r_7z2k5vch310yqzr8`, correctif M1) ;
  non signé, non notarisé (lot 8 reporté)
- **Clients** : API par `tools/recette/api.sh`, terminal par `term.mjs`, fichiers par `files.mjs`
- Procédure suivie : [`docs/exploitation/agent-macos.md`](../exploitation/agent-macos.md), § 3 et § 10

> Réserve : un seul Mac, Apple Silicon, macOS 27. **Non joué** : Mac Intel, macOS 26.

## Résultats (§ 10 de `agent-macos.md`, dans l'ordre)

| Étape | Vérification | Résultat |
|---|---|---|
| 1 | Empreintes du manifeste | **OK** — binaires et archive conformes (`shasum -c`) |
| 1 | Lancement du binaire décompressé (`--help`) | **OK** — pas d'attribut `com.apple.quarantine` (archive récupérée par la CLI Sève, pas par un navigateur) : Gatekeeper n'intervient pas ; le refus sans `xattr -d` n'a pas été provoqué |
| 1 | `codesign -dv` | **OK** — `Signature=adhoc`, `flags=0x20002(adhoc,linker-signed)`, binaire universel |
| 1 | `lipo -info`, `otool -L` | **OK** — `x86_64 arm64` ; `libSystem.B`, `libiconv.2`, `libcharset.1` seulement (même relevé que la chaîne) |
| 2 | `sudo ./install.sh --server-url … --pin … --enrollment-token-file ./jeton.txt` | **OK** — « agent installé ; démon launchd fr.aidalinfo.rmm-agent chargé et démarré », `state = running` ; machine enrôlée dans la console (`macos`, `aarch64`) ; le jeton (fichier 0600, usage unique) supprimé après |
| 2 | Fichiers et droits (§ 6) | **OK** — répertoire, `agent.toml`, `state/`, `state/agent.key` en root 0700/0600, binaire 0755, plist 0644, journal 0640 ; `enrollment_token` absent d'`agent.toml` après l'enrôlement (« jeton d'enrôlement effacé de la configuration ») |
| 3 | `KeepAlive` : `kill -9` de l'agent | **OK** — relancé par launchd 3 s après, reconnecté |
| 4 | `rmm-agent inventory` comparé au poste | **OK** — `Apple Inc.`, `MacBook Air (Mac17,4)`, `Apple M5`, 10 cœurs, 17 179 869 184 octets ; macOS 27.2.1 (26B131) `aarch64` ; volume `/` APFS ; 32 interfaces ; utilisateur de la console ; 135 logiciels (`.app` et `pkgutil`) |
| 5 | Commande `sh` en `System` | **OK** — `id -u` = 0, `root`, 37 ms ; `bash` 3.2.57 |
| 5 | Commande en `LoggedOnUser` | **ÉCHEC puis OK** — défaut **M1** (ci-dessous), corrigé par `3982457` : `id -un` = l'utilisateur de la console, `launchctl print gui/<uid>` accessible, `open -a Calculator` ouvre l'application dans sa session |
| 5 | Délai dépassé en `System` (`sleep 300 &` puis `sleep 300`, délai 3 s) | **OK** — `timed_out` à 3,0 s, aucun `sleep` restant |
| 5 | Délai dépassé et **annulation** en `LoggedOnUser` (le point signalé : `sudo` peut placer le script dans un autre groupe de processus) | **OK** — `timed_out` à 3,0 s, puis `cancelled` après 11 s : aucun `sleep` restant dans les deux cas |
| 6 | Terminal (`term.mjs`, `sh`, `system`) | **OK** — `root`, `xterm-256color`, 30×100 ; `read` et réponse envoyée ; `exit 7` restitué ; `sleep 300 &` tué à la fermeture (session énumérée par `proc_listallpids`/`getsid`) |
| 6 | Redimensionnement en cours de session | non joué |
| 7 | `rmm-agent install-package` avec une **empreinte fausse** | **OK** — refus « empreinte SHA-256 différente de celle annoncée », rien d'exécuté |
| 7 | `.pkg` **non signé** (construit par `pkgbuild --nopayload`, script `postinstall`) | **OK** — `installer` : « The install was successful. », `Succeeded { reboot_required: false }`, code 0, 1,8 s ; répertoire `packages/` vidé après |
| 7 | `.pkg` signé, signé par un certificat non approuvé, `.pkg` qui demande un redémarrage | non joué (pas de certificat de test) |
| 8 | TCC sans accès complet au disque | **OK, conforme au § 4** — `ls ~/Documents` refusé en `System` (root) **et** en `LoggedOnUser` (le processus responsable est le démon) ; l'autorisation n'a pas été donnée (clic de l'administrateur) |
| 9 | Journal `/Library/Logs/rmm-agent/agent.log` | **OK** — écrit, aucun jeton dedans (seule mention : « jeton d'enrôlement effacé de la configuration ») ; rotation non provoquée |
| — | Transfert de fichiers (lot 6, cœur commun) : 100 Mo aller et retour, coupure puis reprise | **OK** — envoi coupé à 40 Mo et repris à l'octet 40 108 032, récupération coupée à 30 Mo et reprise à 30 146 560 ; SHA-256 identiques des deux côtés |
| — | Mise à jour manuelle (§ 3.4) | **OK** — binaire remplacé (`install -m 0755`) puis `launchctl kickstart -k`, lancés par une commande `System` de l'agent lui-même ; nouveau PID, reconnecté, configuration et identité gardées |
| 10 | `rmm-agent uninstall --purge` | voir « Désinstallation » |

## Défaut trouvé

| Défaut | Constat | Correction |
|---|---|---|
| **M1** : commande `LoggedOnUser` impossible sous macOS | `/bin/sh: /var/folders/zz/…/T/rmm-job-….sh: Permission denied` (code 126) : le script était écrit dans le répertoire temporaire du démon root (`std::env::temp_dir()`, 0700 à root), que l'utilisateur ne peut pas traverser, même si le fichier lui était donné (`fchown`). Les tests sous Linux ne le voyaient pas : `/tmp` y est le répertoire temporaire | `3982457` : le script destiné à un autre compte est écrit dans `/tmp` (traversable, bit collant), toujours en 0600, créé en exclusif (`O_EXCL`, refuse un lien symbolique) et donné au seul compte visé ; revérifié sur le Mac (ligne 5 ci-dessus) |

## Désinstallation

`sudo rmm-agent uninstall --purge` (lancé par l'utilisateur) : **OK** — « agent désinstallé, identité et
journaux supprimés » ; ensuite `/Library/Application Support/rmm-agent`, le plist de
`/Library/LaunchDaemons` et `/Library/Logs/rmm-agent` n'existent plus, et `launchctl print
system/fr.aidalinfo.rmm-agent` répond « Could not find service ». Une seconde exécution échoue
proprement (binaire absent). La machine a ensuite été retirée de la console (suppression logique).

## Non vérifié

- Mac Intel, macOS 26 ; Gatekeeper sur un fichier en quarantaine (message de refus).
- Redémarrage du Mac (retour de l'agent au démarrage) ; rotation du journal.
- `.pkg` signés ou demandant un redémarrage ; autorisation TCC donnée puis perdue après une mise à jour.
- Test `l_inventaire_reel_d_un_mac_est_coherent` (`cargo test` sur un Mac : pas de Rust sur ce poste).
- Fonctions absentes de la phase 1 (§ 2) : bureau distant, journaux, correctifs, mise à jour automatique,
  `.pkg` depuis la console.
