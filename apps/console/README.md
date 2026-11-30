# `@rmm/console` — console de la plateforme

Nuxt 4, Nuxt UI 4 et Better Auth dans Nitro (CDC §4.6). L'interface suit la maquette
(`maquette/Modernisation-MeshCentral.zip`) ; son inventaire et les écarts avec le CDC sont dans
[`docs/console/maquette.md`](../../docs/console/maquette.md).

## Ce que contient le socle

| Domaine | Fichiers |
|---|---|
| Better Auth (comptes locaux, `organization`, `admin`, `twoFactor`, `jwt`) | `server/lib/auth.ts`, route `server/api/auth/[...all].ts` |
| Rôles d'organisation `owner`, `admin`, `technician`, `viewer` (S10) | `shared/access.ts` (serveur et interface) |
| Jeton de la couture vers les services Rust (ADR 0002) | plugin `jwt` : `sub`, `email`, `role`, `org_id`, `org_role`, `iss`, `aud`, 5 min (fenêtre de révocation, ADR 0002) |
| Appels à l'API Rust (CDC C.4) | `app/composables/useRmmApi.ts`, `app/utils/token-cache.ts` |
| Filtrage par IP source (S14) | `server/middleware/00.ip-filter.ts`, `server/lib/ip-filter*.ts` |
| Journal d'audit (S8) | `server/lib/audit.ts` (crochet `after` de Better Auth) |
| Courriels (réinitialisation, vérification, invitation), FR/EN | `server/lib/mailer.ts`, `server/lib/mail-templates.ts` (textes), gabarits Maizzle `emails/` compilés dans `server/lib/email/compiled.generated.ts` |
| i18n FR/EN | `i18n/locales/fr.json`, `i18n/locales/en.json` |

Écrans : connexion, vérification en deux étapes, mot de passe oublié, « vérifiez votre boîte mail »,
réinitialisation, acceptation d'invitation, coque (barre latérale, sélecteur d'organisation, thème,
langue), Utilisateurs (membres, invitations, rôles, retrait), Paramètres › Profil, Sécurité (mot de passe,
2FA, codes de secours) et Organisation (nom, suppression).

## Configuration

| Variable | Rôle |
|---|---|
| `DATABASE_URL` | PostgreSQL. Better Auth crée ses tables dans le schéma `auth` (`pnpm db:migrate`), fixé par `server/lib/db.ts` (`search_path` de chaque connexion) ; une instance ancienne dont les tables sont dans `public` ou `rmm` les voit déplacées dans `auth`. |
| `BETTER_AUTH_URL` | URL publique de la console (origine des liens des courriels). |
| `BETTER_AUTH_SECRET` | Secret de Better Auth, 32 caractères au moins. Jamais dans le dépôt. |
| `RMM_JWT_ISSUER`, `RMM_JWT_AUDIENCE` | `iss` et `aud` du jeton (défauts : `BETTER_AUTH_URL`, `rmm-server`). |
| `SMTP_HOST`, `SMTP_PORT`, `SMTP_USER`, `SMTP_PASSWORD`, `SMTP_SECURE`, `SMTP_FROM` | Envoi des courriels. Sans `SMTP_HOST`/`SMTP_PORT` : en développement, le courriel (lien compris) est écrit dans le journal, préfixé `[mail:dev]` ; en production, une erreur est journalisée. |
| `RMM_TRUSTED_PROXIES` | Proxys de confiance (CIDR, séparés par des virgules). `X-Forwarded-For` n'est lu que derrière eux. |
| `RMM_CONSOLE_ALLOWED_CIDRS` | Liste d'IP de l'instance ; vide = non restreint. Une plage invalide empêche le démarrage. |
| `NUXT_PUBLIC_RMM_API_BASE` | Base de l'API Rust ; vide = même origine (`/api/v1` routé par le proxy inverse). |

Créer une organisation est réservé aux **administrateurs de l'instance** (rôle global `admin` du plugin
`admin`). Il n'y a pas d'inscription libre : un compte se crée depuis une invitation.

## Scripts

```bash
pnpm db:migrate        # schéma auth de Better Auth (idempotent, rôle non superutilisateur propriétaire de la base suffisant)
pnpm db:seed           # amorçage de DÉVELOPPEMENT (refusé si NODE_ENV=production)
pnpm cli <commande>    # CLI d'amorçage et d'administration (lot 7) : bootstrap, admin, org, enrollment, ip-allowlist
pnpm dev               # serveur de développement (port $PORT, 3000 par défaut)
pnpm typecheck         # nuxt typecheck
pnpm test              # tests unitaires (sans base)
pnpm test:integration  # Better Auth réel sur PostgreSQL (DATABASE_URL obligatoire)
pnpm email:build       # recompile les gabarits Maizzle (emails/) dans server/lib/email/compiled.generated.ts
pnpm email:check       # échoue si le fichier compilé engagé n'est plus à jour (CI)
```

Courriels : la mise en page s'écrit en Vue + Maizzle dans `emails/` (coque `EmailShell`, un `.vue` par
courriel), les textes FR/EN et les liens sont des jetons `[[clef]]` remplis par `server/lib/mail-templates.ts`.
Maizzle ne tourne qu'à la compilation : le HTML est engagé, le serveur et l'image (construite sans réseau)
n'en dépendent pas. Après une modification d'un gabarit : `pnpm email:build`, puis engager le fichier généré.

On n'exécute rien en local : tout passe par Sève (`seve test`, `seve run`), voir `CLAUDE.md`.

## Recette dans un aperçu Sève

```bash
seve run --preview --detach    # migre, amorce et lance la console sur http://localhost:3000
seve preview mails --json --last   # courriels capturés (réinitialisation, invitation)
seve preview stop
```

### Identifiants de développement (aperçu et poste de dev uniquement, jamais en production)

Mot de passe commun : la valeur de `RMM_SEED_PASSWORD`, fixée à `Apercu-RMM-2026!` dans la clé `preview`
de `.seve/config.yml` (valeur factice, publique).

| Compte | Rôle global | Organisation interne « Aidalinfo (interne) » | Organisation cliente « Cabinet Morel » |
|---|---|---|---|
| `admin@rmm.test` | administrateur de l'instance | propriétaire | propriétaire |
| `tech@rmm.test` | utilisateur | technicien | technicien |
| `lecture@rmm.test` | utilisateur | lecture seule | — |
| `admin@cabinet-morel.test` | utilisateur | — | administrateur |

## Ce qui attend d'autres tâches

- **Listes d'IP par organisation** et **table d'audit** : elles appartiennent au schéma `rmm` des services
  Rust (`crates/server-core/migrations/0004_ip_audit.up.sql`). La console les utilise **dès qu'elles
  existent dans sa base** (`server/lib/rmm-schema.ts`, détection par `to_regclass`) : audit des actions
  d'organisation dans `rmm.audit_log`, liste de l'organisation active lue dans
  `rmm.ip_allowlist_entries` (sur `/api/*`). Sinon, l'audit va en lignes JSON `{"audit": …}` dans le
  journal du serveur et aucune liste par organisation ne s'applique. Les actions de compte (connexion,
  mot de passe, 2FA, administration des utilisateurs) n'ont pas d'organisation : elles vont au journal de
  l'instance `rmm.instance_audit_log` (migration `0009_audit_instance`, ADR 0011) dès qu'il existe, au
  journal du serveur avant. Reste à décider qui migre le schéma `rmm` dans la base de la console (même
  base que les services Rust, ou non).
- Écrans du parc (Appareils, Événements, Serveur) : entrées de navigation désactivées.
