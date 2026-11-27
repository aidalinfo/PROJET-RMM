# ADR 0001 — Lire les journaux d'événements Windows par `EvtQuery` (D1)

- **Statut :** accepté (compilation vérifiée ; exécution à valider sur VM Windows, voir § 6)
- **Date :** 27/11/2026
- **Références :** CDC §4.5 (réserve 1), §15.2 point 9, lot 0 critère 5, lot 3 et ses critères,
  annexe A.3.

## 1. La question

Le CDC (§4.5, réserve 1) n'a pas pu confirmer que les fonctions `EvtQuery`, `EvtNext` et `EvtRender`
existent dans le crate `windows` 0.62.x sous la feature `Win32_System_EventLog` : la page du module
renvoyait 404 sur docs.rs. Repli identifié : WMI (`Win32_NTLogEvent`, crate `wmi`). La question est
bloquante pour le jalon 0 (lot 0, critère 5) et conditionne la conception du lot 3.

## 2. Options

| | **`EvtQuery` (API Windows Event Log, `wevtapi.dll`)** | WMI `Win32_NTLogEvent` (crate `wmi`) |
|---|---|---|
| Journaux couverts | Tous les canaux, y compris les journaux applicatifs (`Microsoft-Windows-…/Operational`) | Journaux « classiques » seulement (Application, System, Security, Setup…) : les canaux du modèle Crimson n'y sont pas |
| Filtrage | XPath évalué par le service Event Log, au plus près des données | WQL traduit en parcours du journal par le fournisseur WMI ; requêtes notoirement lentes sur un gros journal Security |
| Ordre et pagination | `EvtQueryReverseDirection` : du plus récent au plus ancien ; `EvtNext` par lots ; curseur `EventRecordID < n` dans l'XPath | Pas d'ordre garanti, pas de curseur natif : il faut tout énumérer puis trier, contraire au lot 3 critère 3 |
| Champs | XML complet de l'événement (`EvtRenderEventXml`) : `Qualifiers`, `Keywords`, `UserID`, `EventData`… | Projection partielle, champs aplatis |
| Message | `EvtFormatMessage` avec les métadonnées du fournisseur | Message rendu par WMI (mêmes limites, moins de contrôle) |
| Dépendance | Crate `windows` déjà retenu (§4.5) | Crate `wmi` en plus, COM et un service WMI en état de marche |

## 3. Le test réel

### 3.1 Version résolue

`Cargo.lock` résout **`windows` 0.62.2** (et `windows-core` 0.62.2), dépendance de
`crates/agent-windows/Cargo.toml` :

```toml
[target.'cfg(windows)'.dependencies]
windows = { version = "0.62.2", features = ["Win32_Foundation", "Win32_Security", "Win32_System_EventLog"] }
```

`Win32_Security` est nécessaire : dans 0.62.2, `EvtFormatMessage` est sous
`#[cfg(feature = "Win32_Security")]` (son paramètre `EVT_VARIANT` contient un `PSID`).

### 3.2 Chemins et signatures relevés

Relevés dans `windows-0.62.2/src/Windows/Win32/System/EventLog/mod.rs` (source du crate publié sur
crates.io), puis confirmés par la compilation du § 3.3 :

```rust
// windows::Win32::System::EventLog
pub unsafe fn EvtQuery<P1, P2>(session: Option<EVT_HANDLE>, path: P1, query: P2, flags: u32)
    -> windows_core::Result<EVT_HANDLE>
    where P1: Param<PCWSTR>, P2: Param<PCWSTR>;
pub unsafe fn EvtNext(resultset: EVT_HANDLE, events: &mut [isize], timeout: u32, flags: u32,
    returned: *mut u32) -> windows_core::Result<()>;
pub unsafe fn EvtRender(context: Option<EVT_HANDLE>, fragment: EVT_HANDLE, flags: u32,
    buffersize: u32, buffer: Option<*mut c_void>, bufferused: *mut u32, propertycount: *mut u32)
    -> windows_core::Result<()>;
pub unsafe fn EvtOpenPublisherMetadata<P1, P2>(session: Option<EVT_HANDLE>, publisherid: P1,
    logfilepath: P2, locale: u32, flags: u32) -> windows_core::Result<EVT_HANDLE>;
#[cfg(feature = "Win32_Security")]
pub unsafe fn EvtFormatMessage(publishermetadata: Option<EVT_HANDLE>, event: Option<EVT_HANDLE>,
    messageid: u32, values: Option<&[EVT_VARIANT]>, flags: u32, buffer: Option<&mut [u16]>,
    bufferused: *mut u32) -> windows_core::Result<()>;
pub unsafe fn EvtClose(object: EVT_HANDLE) -> windows_core::Result<()>;

pub struct EVT_HANDLE(pub isize);          // implémente windows_core::Free (appelle EvtClose)
pub const EvtQueryChannelPath: EVT_QUERY_FLAGS = EVT_QUERY_FLAGS(1);
pub const EvtQueryReverseDirection: EVT_QUERY_FLAGS = EVT_QUERY_FLAGS(512);
pub const EvtRenderEventXml: EVT_RENDER_FLAGS = EVT_RENDER_FLAGS(1);
pub const EvtFormatMessageEvent: EVT_FORMAT_MESSAGE_FLAGS = EVT_FORMAT_MESSAGE_FLAGS(1);
```

Points d'usage qui en découlent : les paramètres `flags` sont des `u32` (on passe `.0` des
constantes) ; `EvtNext` remplit un `&mut [isize]`, que l'on convertit aussitôt en
`windows::core::Owned<EVT_HANDLE>` ; la taille rendue par `EvtRender` est en **octets**, celle
d'`EvtFormatMessage` en **caractères UTF-16** ; la fin d'un résultat est l'erreur
`ERROR_NO_MORE_ITEMS`.

### 3.3 Compilation

Le code complet de lecture (`crates/agent-windows/src/eventlog/native.rs`), qui appelle chacune de
ces fonctions, passe `cargo clippy --all-targets --locked -- -D warnings` pour les deux cibles
Windows, sur un runner Sève Linux (toolchain 1.99.1, sans édition des liens) :

- job Sève `j_mwy68amwt18x` (`seve run`) : `clippy -p rmm-agent-windows --target
  x86_64-pc-windows-msvc` → succès, `clippy … --target aarch64-pc-windows-msvc` → succès, clippy
  Linux et 39 tests Linux → succès ;
- `seve test` de la tâche (`.seve/workflows/checks.yml`, étapes « Check Windows x86_64 » et
  « Check Windows aarch64 ») : réussi, voir § 7.

## 4. Décision

**D1 = `EvtQuery`.** La lecture des journaux passe par l'API Windows Event Log via le crate `windows`
0.62.2 ; WMI n'est pas retenu, pas même en repli.

Justification :

1. **Les fonctions existent et compilent** (§ 3) : le motif du repli disparaît.
2. **Pagination côté agent (lot 3, critère 3).** `EvtQueryReverseDirection` donne directement l'ordre
   « du plus récent au plus ancien » ; l'agent ne lit que `taille + 1` handles par `EvtNext` et
   rend un curseur `EventRecordID` ; la page suivante filtre `EventRecordID < curseur` dans l'XPath.
   Aucune énumération complète d'un journal Security de plusieurs millions d'entrées. WMI n'offre ni
   ordre garanti ni curseur.
3. **Filtrage côté système.** Niveaux, fournisseurs, identifiants et plage de dates sont évalués par
   le service Event Log (XPath), ce qui conditionne le critère « erreurs des dernières 24 h < 5 s ».
4. **Couverture.** Les journaux applicatifs du lot 3 (`Microsoft-Windows-…/Operational`) ne sont
   accessibles que par cette API.
5. **Champs d'origine pour l'export (lot 3, critère 4).** Le XML rendu est conservé tel quel
   (`EventRecord::raw_xml`).

## 5. Conception retenue (`crates/agent-windows`, module `eventlog`)

- **Portable, testé sur Linux :** construction de l'XPath (`build_query`), échappement des noms de
  fournisseurs (littéral XPath délimité par `'` ou `"`, valeur contenant les deux refusée : XPath 1.0
  n'a pas d'échappement et `concat()` n'est pas garanti par le dialecte du journal), analyse du XML
  rendu (`parse_event_xml`, `roxmltree`, DTD refusées), pagination (`read_page_from` sur une
  `RecordSource`, jamais plus de `taille + 1` enregistrements demandés), taille de page bornée par
  `PageLimits::max_page_size` (200 par défaut). Le niveau 0 (`LogAlways`, celui des événements
  Security) est rendu `Information`, et un filtre `Information` cherche `Level=0 or Level=4`.
- **Windows (`#[cfg(windows)]`) :** `read_page` = `EvtQuery(EvtQueryChannelPath |
  EvtQueryReverseDirection)`, `EvtNext` par lots (256 au plus), `EvtRender(EvtRenderEventXml)`,
  message par `EvtOpenPublisherMetadata` (ouvert une fois par fournisseur et par page) +
  `EvtFormatMessage(EvtFormatMessageEvent)`. Absence de métadonnées ou de message
  (`ERROR_EVT_PUBLISHER_METADATA_NOT_FOUND`, `ERROR_EVT_MESSAGE_NOT_FOUND`,
  `ERROR_EVT_MESSAGE_ID_NOT_FOUND`, `ERROR_EVT_MESSAGE_LOCALE_NOT_FOUND`, `ERROR_MUI_FILE_NOT_FOUND`,
  `ERROR_RESOURCE_TYPE_NOT_FOUND`, `ERROR_FILE_NOT_FOUND`) = `message: None` ;
  `ERROR_EVT_UNRESOLVED_VALUE_INSERT` garde le texte partiel ; toute autre erreur remonte. Tous les
  handles sont possédés par `windows::core::Owned<EVT_HANDLE>` dès leur réception (`EvtClose` au
  `Drop`). Erreurs typées et portables (`EventLogError` : `AccessDenied`, `ChannelNotFound`,
  `InvalidQuery`, `Timeout`, `Win32 { call, code, message }`…).
  Côté API, un journal absent ou désactivé sur le poste (l'agent répond `not_found`) est rendu
  `409` avec le code **`log_unavailable`** et le message de l'agent (borné à 500 caractères), qui
  dit pourquoi ; les autres erreurs de l'agent restent `502 agent_error`.
  **`ForwardedEvents`** (événements transférés depuis d'autres postes, *Security* compris), demandé
  par `log=channel&channel=…`, suit la règle de *Security* (décision du commanditaire du
  2026-11-27) : le serveur reconnaît le nom comme l'agent (blancs retirés, casse ignorée :
  « Forwarded Events », « forwardedevents »), exige le droit `read_security_log` **avant** tout envoi
  à l'agent (refus audité), transmet le nom canonique `ForwardedEvents` et audite chaque lecture ou
  export par `eventlog.security.read`.

## 6. Ce qui reste à valider sur une vraie machine Windows

Rien de ce qui suit n'a été exécuté : la CI ne fait que vérifier les types, sans édition des liens ni
exécution. À faire sur la VM Windows 11 par l'orchestrateur :

1. **Exécution de bout en bout** : `read_page` sur `System`, `Application`, `Setup`, et un journal
   applicatif (`Microsoft-Windows-PowerShell/Operational`) ; pagination complète par curseur sans
   trou ni doublon ; `raw_xml` sans `\0` final.
2. **Journal Security en `SYSTEM`** : lecture réussie depuis le service ; depuis un compte non
   administrateur, l'erreur doit être `AccessDenied`.
3. **Temps de réponse** : filtre « erreurs des dernières 24 h » (`levels = [Critical, Error]`,
   `since = maintenant − 24 h`) sur un poste chargé, première page de 200 en **moins de 5 s**
   (lot 3, critère 2) ; mesurer aussi le coût d'`EvtFormatMessage` (le cache par fournisseur est
   par page).
4. **Messages** : texte rendu pour Service Control Manager 7036 et Security 4624 ; `None` pour un
   fournisseur désinstallé.
5. **Dialecte XPath** : un nom de fournisseur contenant `'` (délimité par `"`) et des crochets dans
   un littéral sont bien acceptés ; la complexité maximale d'une requête (borne
   `MAX_FILTER_VALUES` = 20 fournisseurs + identifiants, choisie par prudence) ; le format de date
   `…T08:00:00.000Z` dans `TimeCreated[@SystemTime>=…]`.

## 7. Preuve CI

`seve test` de la tâche `t_mwy5s3y8kk8h` (rebasée sur `4bbeab6`), run `r_7co5a7xt7lorrjpz`, job
`checks / rust` `j_mwy6cxlc3bj1ki5xoh` : « Format Rust », « Clippy Rust (Linux) », « Tests Rust
(Linux) » (39 tests de `rmm-agent-windows`), puis « Check Windows x86_64 » et « Check Windows
aarch64 » réussis ; le journal montre `Checking windows v0.62.2` puis `Checking rmm-agent-windows`
pour chaque cible. Commandes :

```sh
cargo clippy --all-targets --locked --target x86_64-pc-windows-msvc -p rmm-protocol -p rmm-agent-windows -- -D warnings
cargo clippy --all-targets --locked --target aarch64-pc-windows-msvc -p rmm-protocol -p rmm-agent-windows -- -D warnings
```
