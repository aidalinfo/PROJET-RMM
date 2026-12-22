//! Appels à l'agent Windows Update (WUA) par COM. Fonctions bloquantes, qui initialisent COM sur
//! le fil appelant : à lancer sur un fil dédié.

use rmm_protocol::package::{InstallStatus, UpdateInstallResult, WindowsUpdate};
use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::UpdateAgent::{
    ICategoryCollection, ISearchResult, IStringCollection, IUpdate, IUpdateCollection,
    IUpdateInstaller, IUpdateInstaller2, IUpdateSession, UpdateCollection, UpdateSession,
    irbNeverReboots, orcSucceeded, orcSucceededWithErrors,
};
use windows::core::{BSTR, Interface};

use super::{
    CLASSIFICATION_CATEGORY_TYPE, CLIENT_APPLICATION_ID, InstallOutcome, SEARCH_CRITERIA,
    decimal_to_u64, failed, hresult_text, is_success, not_found, requested_ids, same_id,
    update_status,
};
use crate::SystemError;

/// COM initialisé sur ce fil (appartement multithread) jusqu'à la fin de la portée. Les objets COM
/// doivent être libérés avant lui : chaque fonction publique le crée en premier.
struct Com;

impl Com {
    fn init() -> Result<Self, SystemError> {
        // SAFETY : pas de réservé ; appariée à `CoUninitialize` dans `Drop`. S_FALSE (déjà
        // initialisé dans le même mode) est un succès et doit aussi être apparié.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|error| SystemError::from_windows("CoInitializeEx", &error))?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY : appariée au `CoInitializeEx` réussi de `init`, sur le même fil.
        unsafe { CoUninitialize() };
    }
}

fn wua(call: &'static str) -> impl Fn(windows::core::Error) -> SystemError {
    move |error| SystemError::from_windows(call, &error)
}

/// Correctifs en attente (`IsInstalled=0 and IsHidden=0`).
pub fn list() -> Result<Vec<WindowsUpdate>, SystemError> {
    let _com = Com::init()?;
    let session = session()?;
    let updates = search(&session)?;
    // SAFETY : collection valide rendue par WUA.
    let count = unsafe { updates.Count() }.map_err(wua("IUpdateCollection::Count"))?;
    let mut list = Vec::new();
    for index in 0..count {
        // SAFETY : indice dans les bornes de la collection.
        let update = unsafe { updates.get_Item(index) }.map_err(wua("IUpdateCollection::Item"))?;
        list.push(describe(&update)?);
    }
    Ok(list)
}

/// Installe les correctifs demandés (par `UpdateID`) parmi ceux en attente.
pub fn install(update_ids: &[String]) -> Result<InstallOutcome, SystemError> {
    let _com = Com::init()?;
    install_inner(update_ids)
}

fn session() -> Result<IUpdateSession, SystemError> {
    // SAFETY : CLSID et interface du SDK ; le serveur `wuapi.dll` est in-process.
    let session: IUpdateSession =
        unsafe { CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER) }
            .map_err(wua("CoCreateInstance(UpdateSession)"))?;
    // SAFETY : chaîne BSTR valide pendant l'appel.
    unsafe { session.SetClientApplicationID(&BSTR::from(CLIENT_APPLICATION_ID)) }
        .map_err(wua("IUpdateSession::ClientApplicationID"))?;
    Ok(session)
}

fn search(session: &IUpdateSession) -> Result<IUpdateCollection, SystemError> {
    // SAFETY : session valide.
    let searcher =
        unsafe { session.CreateUpdateSearcher() }.map_err(wua("CreateUpdateSearcher"))?;
    // SAFETY : critère BSTR valide pendant l'appel. Recherche synchrone (en ligne, source du poste).
    let result = unsafe { searcher.Search(&BSTR::from(SEARCH_CRITERIA)) }
        .map_err(wua("IUpdateSearcher::Search"))?;
    // SAFETY : résultat valide.
    let code = unsafe { result.ResultCode() }.map_err(wua("ISearchResult::ResultCode"))?;
    if code != orcSucceeded && code != orcSucceededWithErrors {
        return Err(SystemError::other(
            "IUpdateSearcher::Search",
            format!("recherche terminée avec le code de résultat {}", code.0),
        ));
    }
    if code == orcSucceededWithErrors {
        // Liste rendue mais peut-être incomplète : les codes des avertissements vont au journal.
        tracing::warn!(
            codes = ?search_warnings(&result),
            "recherche des correctifs terminée avec des erreurs : relevé peut-être incomplet"
        );
    }
    // SAFETY : résultat valide.
    unsafe { result.Updates() }.map_err(wua("ISearchResult::Updates"))
}

/// `HResult` des avertissements d'une recherche, en hexadécimal.
fn search_warnings(result: &ISearchResult) -> Vec<String> {
    // SAFETY : résultat valide ; indices dans les bornes de la collection.
    unsafe {
        let Ok(warnings) = result.Warnings() else {
            return Vec::new();
        };
        (0..warnings.Count().unwrap_or(0))
            .filter_map(|index| warnings.get_Item(index).ok()?.HResult().ok())
            .map(hresult_text)
            .collect()
    }
}

fn update_id(update: &IUpdate) -> Result<(String, u32), SystemError> {
    // SAFETY : correctif valide rendu par WUA.
    let identity = unsafe { update.Identity() }.map_err(wua("IUpdate::Identity"))?;
    // SAFETY : identité valide.
    let id = unsafe { identity.UpdateID() }.map_err(wua("IUpdateIdentity::UpdateID"))?;
    // SAFETY : identité valide.
    let revision =
        unsafe { identity.RevisionNumber() }.map_err(wua("IUpdateIdentity::RevisionNumber"))?;
    Ok((id.to_string(), u32::try_from(revision).unwrap_or(0)))
}

fn describe(update: &IUpdate) -> Result<WindowsUpdate, SystemError> {
    let (update_id, revision) = update_id(update)?;
    // SAFETY : correctif valide ; chaque accesseur rend une valeur possédée.
    unsafe {
        let title = update.Title().map_err(wua("IUpdate::Title"))?.to_string();
        let kb_article_ids = strings(
            &update
                .KBArticleIDs()
                .map_err(wua("IUpdate::KBArticleIDs"))?,
        )?;
        let classification =
            classification(&update.Categories().map_err(wua("IUpdate::Categories"))?);
        let severity = update
            .MsrcSeverity()
            .ok()
            .map(|text| text.to_string())
            .filter(|text| !text.is_empty());
        let size_bytes = update.MaxDownloadSize().ok().and_then(|size| {
            decimal_to_u64(
                size.Hi32,
                size.Anonymous2.Lo64,
                size.Anonymous1.Anonymous.scale,
                size.Anonymous1.Anonymous.sign,
            )
        });
        let is_downloaded = update
            .IsDownloaded()
            .map_err(wua("IUpdate::IsDownloaded"))?
            .as_bool();
        let reboot_required = update
            .InstallationBehavior()
            .and_then(|behavior| behavior.RebootBehavior())
            .is_ok_and(|behavior| behavior != irbNeverReboots);
        Ok(WindowsUpdate {
            update_id,
            revision,
            title,
            kb_article_ids,
            classification,
            severity,
            size_bytes,
            is_downloaded,
            reboot_required,
        })
    }
}

fn strings(collection: &IStringCollection) -> Result<Vec<String>, SystemError> {
    // SAFETY : collection valide ; indices dans ses bornes.
    unsafe {
        let count = collection
            .Count()
            .map_err(wua("IStringCollection::Count"))?;
        (0..count)
            .map(|index| {
                collection
                    .get_Item(index)
                    .map(|text| text.to_string())
                    .map_err(wua("IStringCollection::Item"))
            })
            .collect()
    }
}

/// Nom de la première catégorie de type `UpdateClassification`.
fn classification(categories: &ICategoryCollection) -> Option<String> {
    // SAFETY : collection valide ; indices dans ses bornes.
    unsafe {
        let count = categories.Count().ok()?;
        (0..count).find_map(|index| {
            let category = categories.get_Item(index).ok()?;
            let kind = category.Type().ok()?;
            if kind == CLASSIFICATION_CATEGORY_TYPE {
                category.Name().ok().map(|name| name.to_string())
            } else {
                None
            }
        })
    }
}

fn new_collection() -> Result<IUpdateCollection, SystemError> {
    // SAFETY : CLSID et interface du SDK.
    unsafe { CoCreateInstance(&UpdateCollection, None, CLSCTX_INPROC_SERVER) }
        .map_err(wua("CoCreateInstance(UpdateCollection)"))
}

/// Correctif retenu pour l'installation.
struct Selected {
    id: String,
    title: String,
    update: IUpdate,
}

fn install_inner(update_ids: &[String]) -> Result<InstallOutcome, SystemError> {
    let requested = requested_ids(update_ids);
    let session = session()?;
    let available = search(&session)?;

    // Rapprochement des identifiants demandés avec les correctifs en attente.
    let mut selected: Vec<Selected> = Vec::new();
    // SAFETY : collection valide ; indices dans ses bornes.
    let count = unsafe { available.Count() }.map_err(wua("IUpdateCollection::Count"))?;
    for index in 0..count {
        // SAFETY : idem.
        let update =
            unsafe { available.get_Item(index) }.map_err(wua("IUpdateCollection::Item"))?;
        let (id, _) = update_id(&update)?;
        if requested.iter().any(|wanted| same_id(wanted, &id))
            && !selected.iter().any(|known| same_id(&known.id, &id))
        {
            // SAFETY : correctif valide.
            let title = unsafe { update.Title() }
                .map(|title| title.to_string())
                .unwrap_or_default();
            selected.push(Selected { id, title, update });
        }
    }

    let mut results: Vec<UpdateInstallResult> = Vec::new();
    let mut reboot_required = false;
    let mut installable: Vec<&Selected> = Vec::new();

    if !selected.is_empty() {
        // SAFETY : session valide.
        let installer =
            unsafe { session.CreateUpdateInstaller() }.map_err(wua("CreateUpdateInstaller"))?;
        // SAFETY : installeur valide.
        let blocked = unsafe { installer.RebootRequiredBeforeInstallation() }
            .map(|value| value.as_bool())
            .unwrap_or(false);
        if blocked {
            reboot_required = true;
            for update in &selected {
                results.push(failed(
                    &update.id,
                    "redémarrage du poste requis avant toute nouvelle installation",
                    None,
                ));
            }
        } else {
            for update in &selected {
                match accept_eula(update) {
                    Ok(()) => installable.push(update),
                    Err(error) => results.push(failed(
                        &update.id,
                        format!("contrat de licence non accepté : {error}"),
                        Some(error.code as i32),
                    )),
                }
            }
            let download_failures = download(&session, &installable)?;
            installable.retain(|update| {
                match download_failures
                    .iter()
                    .find(|(id, _)| same_id(id, &update.id))
                {
                    Some((id, hresult)) => {
                        results.push(failed(
                            id,
                            format!("téléchargement en échec ({})", hresult_text(*hresult)),
                            Some(*hresult),
                        ));
                        false
                    }
                    None => true,
                }
            });
            if !installable.is_empty() {
                let (installed, reboot) = run_install(&installer, &installable)?;
                reboot_required |= reboot;
                results.extend(installed);
            }
        }
    }

    // Un résultat par identifiant demandé, dans l'ordre de la demande.
    let ordered = requested
        .iter()
        .map(|wanted| {
            results
                .iter()
                .find(|result| same_id(&result.update_id, wanted))
                .cloned()
                .unwrap_or_else(|| not_found(wanted))
        })
        .collect();
    Ok(InstallOutcome {
        results: ordered,
        reboot_required,
    })
}

/// Accepte le contrat de licence du correctif s'il en a un non encore accepté (voir le module).
fn accept_eula(update: &Selected) -> Result<(), SystemError> {
    // SAFETY : correctif valide.
    let accepted = unsafe { update.update.EulaAccepted() }
        .map_err(wua("IUpdate::EulaAccepted"))?
        .as_bool();
    if !accepted {
        // SAFETY : idem.
        unsafe { update.update.AcceptEula() }.map_err(wua("IUpdate::AcceptEula"))?;
        tracing::info!(
            update_id = %update.id,
            title = %update.title,
            "contrat de licence du correctif accepté (installation déclenchée depuis la console)"
        );
    }
    Ok(())
}

/// Télécharge ceux qui ne le sont pas encore ; rend les échecs `(UpdateID, HResult)`.
fn download(
    session: &IUpdateSession,
    updates: &[&Selected],
) -> Result<Vec<(String, i32)>, SystemError> {
    let pending: Vec<&Selected> = updates
        .iter()
        .copied()
        // SAFETY : correctif valide.
        .filter(|update| {
            !unsafe { update.update.IsDownloaded() }.is_ok_and(|value| value.as_bool())
        })
        .collect();
    if pending.is_empty() {
        return Ok(Vec::new());
    }
    let collection = new_collection()?;
    for update in &pending {
        // SAFETY : collection et correctif valides.
        unsafe { collection.Add(&update.update) }.map_err(wua("IUpdateCollection::Add"))?;
    }
    // SAFETY : session valide.
    let downloader =
        unsafe { session.CreateUpdateDownloader() }.map_err(wua("CreateUpdateDownloader"))?;
    // SAFETY : collection valide.
    unsafe { downloader.SetUpdates(&collection) }.map_err(wua("IUpdateDownloader::Updates"))?;
    tracing::info!(count = pending.len(), "téléchargement des correctifs");
    // SAFETY : téléchargeur prêt. Appel synchrone.
    let result = match unsafe { downloader.Download() } {
        Ok(result) => result,
        Err(error) => {
            tracing::warn!(%error, "téléchargement des correctifs en échec");
            return Ok(pending
                .iter()
                .map(|update| (update.id.clone(), error.code().0))
                .collect());
        }
    };
    let mut failures = Vec::new();
    for (index, update) in pending.iter().enumerate() {
        let index = i32::try_from(index).unwrap_or(i32::MAX);
        // SAFETY : indice dans les bornes de la collection téléchargée.
        let outcome = unsafe { result.GetUpdateResult(index) }.and_then(|item| {
            // SAFETY : résultat valide.
            unsafe { Ok((item.ResultCode()?, item.HResult()?)) }
        });
        match outcome {
            Ok((code, _)) if is_success(code.0) => {}
            Ok((_, hresult)) => failures.push((update.id.clone(), hresult)),
            Err(error) => failures.push((update.id.clone(), error.code().0)),
        }
    }
    Ok(failures)
}

/// Installe `updates` ; rend un résultat par correctif et le redémarrage requis.
fn run_install(
    installer: &IUpdateInstaller,
    updates: &[&Selected],
) -> Result<(Vec<UpdateInstallResult>, bool), SystemError> {
    let collection = new_collection()?;
    for update in updates {
        // SAFETY : collection et correctif valides.
        unsafe { collection.Add(&update.update) }.map_err(wua("IUpdateCollection::Add"))?;
    }
    // SAFETY : installeur et collection valides.
    unsafe { installer.SetUpdates(&collection) }.map_err(wua("IUpdateInstaller::Updates"))?;
    match installer.cast::<IUpdateInstaller2>() {
        // SAFETY : interface valide.
        Ok(quiet) => {
            if let Err(error) = unsafe { quiet.SetForceQuiet(VARIANT_TRUE) } {
                tracing::warn!(%error, "mode silencieux forcé indisponible");
            }
        }
        Err(error) => tracing::warn!(%error, "IUpdateInstaller2 indisponible"),
    }
    tracing::info!(count = updates.len(), "installation des correctifs");
    // SAFETY : installeur prêt. Appel synchrone.
    let result = match unsafe { installer.Install() } {
        Ok(result) => result,
        Err(error) => {
            tracing::warn!(%error, "installation des correctifs en échec");
            let hresult = error.code().0;
            let results = updates
                .iter()
                .map(|update| {
                    failed(
                        &update.id,
                        format!("installation refusée ({})", hresult_text(hresult)),
                        Some(hresult),
                    )
                })
                .collect();
            return Ok((results, false));
        }
    };
    let mut results = Vec::new();
    for (index, update) in updates.iter().enumerate() {
        let index = i32::try_from(index).unwrap_or(i32::MAX);
        // SAFETY : indice dans les bornes de la collection installée.
        let item = unsafe { result.GetUpdateResult(index) };
        let entry = match item {
            Ok(item) => {
                // SAFETY : résultat valide.
                let (code, hresult, reboot) = unsafe {
                    (
                        item.ResultCode().map(|code| code.0).unwrap_or(-1),
                        item.HResult().unwrap_or(0),
                        item.RebootRequired().is_ok_and(|value| value.as_bool()),
                    )
                };
                UpdateInstallResult {
                    update_id: update.id.clone(),
                    status: update_status(code, hresult, reboot),
                    hresult: Some(hresult),
                }
            }
            Err(error) => failed(
                &update.id,
                format!("résultat illisible ({})", hresult_text(error.code().0)),
                Some(error.code().0),
            ),
        };
        results.push(entry);
    }
    // SAFETY : résultat valide.
    let reboot = unsafe { result.RebootRequired() }.is_ok_and(|value| value.as_bool())
        || results.iter().any(|result| {
            matches!(
                result.status,
                InstallStatus::Succeeded {
                    reboot_required: true
                }
            )
        });
    Ok((results, reboot))
}
