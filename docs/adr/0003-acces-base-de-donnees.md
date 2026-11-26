# ADR 0003 — Accès à la base de données côté Rust : sqlx, requêtes à l'exécution (D3)

- Statut : accepté
- Date : 27/11/2026
- Portée : services Rust (`crates/server-*`), PostgreSQL seul (CDC §4.3 mécanisme 12)

## Contexte

Le CDC (§4.5, fin) laisse au jalon 0 le choix entre `sqlx` et `SeaORM`, avec un critère : *les services
Rust n'ont pas besoin d'un ORM riche, ils ont besoin que les requêtes soient correctes*. Penchant : `sqlx`.

Contraintes réelles de l'outillage :

- les jobs de CI n'ont pas de base **à la compilation** (seul le job `rust-db` a un PostgreSQL, et seulement
  à l'exécution des tests) ;
- les runners n'ont pas `sqlx-cli`, ni d'ailleurs de Rust sur l'hôte (`seve/setup-rust@v1` dans les
  workflows, `tools/seve-cargo.sh` pour une commande ponctuelle) ;
- le cloisonnement (ADR 0004) exige que **chaque** requête filtre par organisation : il faut pouvoir lire
  le SQL et le tester, pas le deviner derrière un générateur.

## Options

1. **sqlx, macros `query!` vérifiées à la compilation.** Vérification du SQL contre le schéma à la
   compilation, mais il faut une base à la compilation, ou le mode hors ligne : un dossier `.sqlx/` engagé,
   régénéré par `cargo sqlx prepare` (donc `sqlx-cli`, installé à chaque fois dans un job à services) **à
   chaque modification de requête**, puis rapatrié à la main comme `Cargo.lock`. Un `.sqlx/` périmé casse
   la compilation de tout le monde.
2. **sqlx, requêtes à l'exécution (`query`, `query_as` + `derive(FromRow)`)**, couvertes par des tests contre
   une vraie base dans le job `rust-db`. Le SQL est écrit en clair ; une requête fausse échoue au premier
   test qui l'exécute.
3. **SeaORM.** Constructeur de requêtes typé sur des entités écrites à la main.

## Test réel

Deux prototypes minimaux compilés à froid sur un runner Sève (job `j_mwy6hriy0uhs`, `seve run`, Rust 1.99.1,
4 cœurs) : une entité `machines` et une requête filtrée par `organization_id`.

| | `sqlx` 0.8.6 (`postgres`, `runtime-tokio`, `tls-rustls-ring-webpki`, `migrate`, `macros`) | `sea-orm` 1.1.20 (`sqlx-postgres`, `runtime-tokio-rustls`, `macros`) |
|---|---|---|
| Paquets distincts (`cargo tree -e normal`) | 189 | 193 |
| Compilation debug à froid | 13 s | 13 s |
| Dépend de `sqlx` | — | **oui** : `sea-orm 1.1.20 → sqlx 0.8.6` |
| En plus, même sans fonctionnalités par défaut | — | `sea-query`, `sea-query-binder`, `ouroboros`, `chrono`, `rust_decimal`, `bigdecimal`, `pgvector`, `nix`, `strum`… |

Les chiffres de compilation **ne départagent pas** les deux options ; il ne faut pas leur faire dire plus.
Ce que le test établit est structurel : **SeaORM est sqlx plus une couche**. Et ni l'une ni l'autre ne vérifie
le SQL contre le schéma sans base : SeaORM vérifie les noms de colonnes contre des entités qu'on écrit
soi-même, ce qui n'est pas le critère du CDC (que les requêtes soient correctes **contre la base**).

La preuve que l'option 2 tient : le crate `rmm-server-core` (ce lot) est écrit ainsi, et ses requêtes —
dépôts des lots 0 à 3, test d'étanchéité C3, migrations aller-retour — sont exécutées contre PostgreSQL à
chaque CI par le job `rust-db` (`cargo test -p rmm-server-core --locked -- --ignored`).

## Décision

**sqlx 0.8, requêtes à l'exécution** (`sqlx::query`, `sqlx::query_as`, `sqlx::query_scalar`), chaque requête
exercée par un test contre une vraie base dans le job `rust-db`. Les fonctionnalités `macros` et `migrate`
sont activées pour `sqlx::migrate!` (migrations embarquées à la compilation, sans base) et
`derive(FromRow)` ; les macros `query!` ne sont **pas** utilisées.

## Conséquences

- Une requête fausse (colonne inconnue, type incompatible) se voit au test, pas à la compilation. D'où la
  règle : **toute fonction d'accès aux données a au moins un test qui l'exécute dans `rust-db`** — le test
  C3 appelle chaque fonction de lecture, liste, mise à jour et suppression de chaque ressource.
- Pas de `.sqlx/` à régénérer ni de `sqlx-cli` dans les jobs.
- Passer à `query!`/`query_as!` plus tard reste mécanique (mêmes requêtes, mêmes types) le jour où un job sait
  régénérer et engager `.sqlx/` sans aller-retour manuel.
- Les colonnes à valeurs fermées (statuts, shells, contextes) sont du texte avec contrainte `CHECK`, converties
  par des `match` exhaustifs : une valeur inattendue en base est une erreur typée, pas un défaut silencieux.
