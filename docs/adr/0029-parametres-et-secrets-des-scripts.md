# ADR 0029 — Paramètres et secrets d'un script exécuté

- **Statut :** acceptée
- **Date :** 7 décembre 2026
- **Tâche Sève :** `t_mxd5knx5uzam` (issue #97)
- **Points du CDC :** §4.3 mécanisme 6 (exécution, annexe C.6), S8 (journalisation), S11 (aucun secret
  en argument de ligne de commande), §7.5 (cloisonnement)

## Contexte

Un script lancé depuis la console ou le MCP ne recevait aucun paramètre (`$#` vaut 0) : pour un
`-DryRun`, un nom de réseau ou une clé Wi-Fi, il fallait une copie du script par variante, et la clé
finissait en clair dans le corps du script, donc dans la bibliothèque, l'ordre conservé et le journal
d'audit (`command.run` garde le texte intégral).

## Options

1. **Arguments de l'interpréteur** (`-File <script> <args>`, `bash <script> <args>`). Écarté : la ligne
   de commande d'un processus est lisible par tous les comptes du poste (`/proc/<pid>/cmdline`, `ps`,
   outils Windows) — contraire à S11 pour un secret — et chaque interpréteur a ses règles de citation
   (`cmd` en particulier).
2. **Préambule injecté dans le fichier du script** (`export NOM='…'`). Écarté : décale les numéros de
   ligne, casse un bloc `param()` PowerShell (cf. #96), et impose un échappement par interpréteur.
3. **Variables d'environnement de l'interpréteur (retenu).** Un seul mécanisme pour les quatre
   interpréteurs (`$NOM`, `$env:NOM`, `%NOM%`) ; l'environnement d'un processus n'est lisible que par
   son compte et par root/administrateurs.

## Décision

- **Protocole.** `RunCommand.parameters: [{name, value}]`, absent d'un ordre sans paramètre (trame
  inchangée). Règles communes à l'agent et au serveur (`rmm_protocol::command::check_parameters`) :
  nom `[A-Za-z_][A-Za-z0-9_]*` de 64 caractères au plus, doublons refusés sans tenir compte de la casse
  (Windows), noms réservés refusés (`PATH`, `IFS`, `BASH_ENV`, `ComSpec`, `SystemRoot`, `TEMP`…, et les
  préfixes `LD_`, `DYLD_`, `BASH_FUNC_`), 32 paramètres et 4 Kio par valeur au plus, pas de caractère
  nul. Le `Debug` de la valeur l'affiche `***` : aucun journal ne la reprend par mégarde.
- **Capacité d'agent `command_parameters`.** Un agent antérieur ignorerait le champ et lancerait le
  script sans ses paramètres (un `DRY_RUN` perdu agirait pour de bon). Le serveur n'envoie donc un
  ordre paramétré qu'aux agents qui l'annoncent ; les autres reçoivent un résultat `failed` explicite
  (« agent trop ancien… ») et l'audit `command.run` les liste (`parameters_unsupported`).
- **Agents.** Linux et macOS en `System` : `Command::envs`. Linux en `LoggedOnUser` : ajoutées à
  l'environnement complet du compte cible (après son effacement). macOS en `LoggedOnUser` : `sudo`
  repart d'un environnement neuf, les variables le traversent par `--preserve-env=<noms>` (les noms
  seuls dans la ligne de commande ; permis à root par la règle `root ALL = (ALL) ALL` du `sudoers` de
  macOS). Windows : bloc d'environnement Unicode du compte (service ou `CreateEnvironmentBlock` de
  l'utilisateur) complété, la variable de même nom remplacée sans tenir compte de la casse
  (`agent-windows/src/exec/environment.rs`).
- **Bibliothèque.** Un script déclare ses paramètres (`scripts.parameters`) : nom, description, valeur
  par défaut, secret. **Un secret n'a pas de valeur par défaut** (elle serait conservée en clair) ;
  contrainte vérifiée par le code et par un `CHECK` de la migration `0028`. Au lancement, seuls les
  paramètres déclarés sont admis ; un absent prend son défaut, sans défaut la demande est refusée.
  Un script en clair porte des paramètres libres, chacun marqué secret ou non.
- **Secrets jamais conservés.** La valeur d'un secret ne vit qu'en mémoire du service API, le temps de
  l'envoi aux agents (la passerelle est dans le même processus, `AgentHub` ne persiste rien). L'ordre
  (`command_jobs.parameters`) et le journal d'audit gardent le nom et la marque `secret`, jamais la
  valeur ; un `CHECK` refuse une valeur secrète en base. Les valeurs non secrètes sont conservées et
  journalisées comme le script lui-même.
- **Agents IA (MCP).** `execution_propose` accepte des paramètres **non secrets**, figés dans la demande
  (`ai_action_request.parameters`) et affichés à la personne qui valide. Un secret ne peut pas
  attendre la validation sans être conservé : un script à paramètre secret se lance depuis la console.

## Test réel

- Agent Linux (`crates/agent/tests/orders.rs`) : un ordre paramétré lit `$DRY_RUN` et `$RESEAU`, `$#`
  reste 0 ; un nom réservé (`LD_PRELOAD`) est refusé sans exécuter. Moteur Unix : la valeur n'apparaît
  pas dans `/proc/<pid>/cmdline` ; le compte cible garde son environnement propre plus les paramètres.
- Serveur (`crates/server-api/tests/executions.rs`) : valeurs envoyées à l'agent récent, rien à
  l'ancien (`failed`), secret absent de la réponse, de la relecture, de la liste et du journal d'audit.
- Windows (calcul du bloc, vérifié hors Windows) et le chemin `sudo --preserve-env` de macOS ne sont
  pas éprouvés par la CI : recette sur une VM Windows et sur un Mac avant la diffusion des agents.

## Conséquences

- `crates/protocol` change : les agents doivent être reconstruits et republiés à la release (serveur
  d'abord). Tant qu'un agent n'est pas à jour, ses ordres paramétrés échouent explicitement ; les ordres
  sans paramètre ne changent pas.
- Une tâche planifiée (#98) ne peut pas porter de secret ; elle reprend les valeurs non secrètes.
