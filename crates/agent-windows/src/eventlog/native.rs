//! Appel au système : `EvtQuery`, `EvtNext`, `EvtRender`, `EvtOpenPublisherMetadata`,
//! `EvtFormatMessage` (`wevtapi.dll`), par le crate `windows` 0.62.
//!
//! Chaque handle rendu par le système est confié dès sa réception à
//! `windows::core::Owned<EVT_HANDLE>`, dont le `Drop` appelle `EvtClose` (`EVT_HANDLE` implémente
//! `windows::core::Free`) : aucun chemin d'erreur ne laisse de handle ouvert.

use std::collections::HashMap;

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_EVT_CHANNEL_NOT_FOUND, ERROR_EVT_INVALID_CHANNEL_PATH,
    ERROR_EVT_INVALID_OPERATION_OVER_ENABLED_DIRECT_CHANNEL, ERROR_EVT_INVALID_QUERY,
    ERROR_EVT_MESSAGE_ID_NOT_FOUND, ERROR_EVT_MESSAGE_LOCALE_NOT_FOUND,
    ERROR_EVT_MESSAGE_NOT_FOUND, ERROR_EVT_PUBLISHER_METADATA_NOT_FOUND,
    ERROR_EVT_UNRESOLVED_VALUE_INSERT, ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER,
    ERROR_MUI_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_RESOURCE_TYPE_NOT_FOUND, ERROR_TIMEOUT,
    WIN32_ERROR,
};
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EVT_VARIANT, EvtChannelConfigEnabled, EvtFormatMessage, EvtFormatMessageEvent,
    EvtGetChannelConfigProperty, EvtNext, EvtOpenChannelConfig, EvtOpenPublisherMetadata, EvtQuery,
    EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml, EvtVarTypeBoolean,
};
use windows::core::{HSTRING, Owned, PCWSTR};

use super::error::win32;
use super::page::MAX_BATCH_EVENTS;
use super::{
    EventLogError, EventPage, EventRecord, PageLimits, PageRequest, RecordSource, build_query,
    decode_event, effective_page_size, explain_disabled, read_page_from,
};

// Les codes de la traduction portable (`error::win32`) sont ceux du système.
const _: () = {
    assert!(ERROR_ACCESS_DENIED.0 == win32::ACCESS_DENIED);
    assert!(ERROR_TIMEOUT.0 == win32::TIMEOUT);
    assert!(ERROR_EVT_INVALID_CHANNEL_PATH.0 == win32::EVT_INVALID_CHANNEL_PATH);
    assert!(ERROR_EVT_INVALID_QUERY.0 == win32::EVT_INVALID_QUERY);
    assert!(ERROR_EVT_CHANNEL_NOT_FOUND.0 == win32::EVT_CHANNEL_NOT_FOUND);
    assert!(
        ERROR_EVT_INVALID_OPERATION_OVER_ENABLED_DIRECT_CHANNEL.0
            == win32::EVT_INVALID_OPERATION_OVER_ENABLED_DIRECT_CHANNEL
    );
};

/// Délai d'attente d'`EvtNext`, en millisecondes.
const NEXT_TIMEOUT_MS: u32 = 10_000;

/// Lit une page d'un journal, du plus récent au plus ancien.
///
/// La taille de page est ramenée à `limits.max_page_size` ; au plus `taille + 1` événements sont
/// lus dans le journal (CDC lot 3, critère 3). Un journal désactivé sur le poste est signalé
/// ([`EventLogError::ChannelDisabled`]) au lieu d'une première page vide ou d'un échec opaque.
pub fn read_page(request: &PageRequest, limits: &PageLimits) -> Result<EventPage, EventLogError> {
    request.channel.validate()?;
    let page_size = effective_page_size(request.page_size, limits)?;
    let query = build_query(&request.filter, request.cursor)?;
    let channel = request.channel.path();
    let result = query_page(channel, &query, page_size);
    explain_disabled(result, request.cursor.is_none(), channel, || {
        channel_enabled(channel)
    })
}

/// État « activé » du journal (`EvtChannelConfigEnabled`) ; `None` si sa configuration est
/// illisible.
fn channel_enabled(channel: &str) -> Option<bool> {
    // SAFETY : chaîne HSTRING vivante pendant l'appel ; le handle rendu est aussitôt possédé.
    let config = unsafe { EvtOpenChannelConfig(None, &HSTRING::from(channel), 0) }
        .inspect_err(|error| tracing::debug!(channel, %error, "configuration du journal illisible"))
        .ok()?;
    // SAFETY : handle valide rendu par EvtOpenChannelConfig, possédé par nous seuls.
    let config = unsafe { Owned::new(config) };
    let mut value = EVT_VARIANT::default();
    let mut used = 0u32;
    let size = u32::try_from(std::mem::size_of::<EVT_VARIANT>()).unwrap_or(u32::MAX);
    // SAFETY : `value` est un EVT_VARIANT de `size` octets, vivant pendant l'appel ; une propriété
    // booléenne tient dans la variante elle-même (pas de tampon supplémentaire).
    unsafe {
        EvtGetChannelConfigProperty(
            *config,
            EvtChannelConfigEnabled,
            0,
            size,
            Some(&mut value),
            &mut used,
        )
    }
    .inspect_err(|error| tracing::debug!(channel, %error, "état du journal illisible"))
    .ok()?;
    if value.Type != EvtVarTypeBoolean.0 as u32 {
        return None;
    }
    // SAFETY : le type annoncé est booléen : c'est le champ `BooleanVal` qui est renseigné.
    Some(unsafe { value.Anonymous.BooleanVal }.as_bool())
}

/// Requête `EvtQuery` sur `channel`, puis lecture d'une page.
fn query_page(channel: &str, query: &str, page_size: u32) -> Result<EventPage, EventLogError> {
    let flags = EvtQueryChannelPath.0 | EvtQueryReverseDirection.0;
    // SAFETY : les deux chaînes sont des HSTRING terminées par un zéro, vivantes pendant l'appel ;
    // le handle rendu est aussitôt confié à `Owned`.
    let handle = unsafe { EvtQuery(None, &HSTRING::from(channel), &HSTRING::from(query), flags) }
        .map_err(|e| map_error("EvtQuery", channel, &e))?;
    // SAFETY : handle valide rendu par EvtQuery, possédé par nous seuls.
    let query_handle = unsafe { Owned::new(handle) };

    let mut source = QuerySource {
        query: query_handle,
        channel: channel.to_owned(),
        publishers: HashMap::new(),
    };
    read_page_from(&mut source, page_size)
}

/// Résultat d'une requête `EvtQuery`, avec le cache des métadonnées de fournisseurs (une ouverture
/// par fournisseur et par page, pas par événement).
struct QuerySource {
    query: Owned<EVT_HANDLE>,
    channel: String,
    /// `None` : le fournisseur ne publie pas de métadonnées sur ce poste.
    publishers: HashMap<String, Option<Owned<EVT_HANDLE>>>,
}

impl RecordSource for QuerySource {
    fn next_batch(&mut self, max: usize) -> Result<Option<Vec<EventRecord>>, EventLogError> {
        let mut raw = vec![0isize; max.clamp(1, MAX_BATCH_EVENTS)];
        let mut returned = 0u32;
        // SAFETY : `raw` est un tampon valide de la taille annoncée ; `returned` est une sortie.
        let next = unsafe { EvtNext(*self.query, &mut raw, NEXT_TIMEOUT_MS, 0, &mut returned) };
        if let Err(error) = next {
            return match WIN32_ERROR::from_error(&error) {
                Some(ERROR_NO_MORE_ITEMS) => Ok(None),
                _ => Err(map_error("EvtNext", &self.channel, &error)),
            };
        }
        let count = (returned as usize).min(raw.len());
        // Succès sans événement : la fin, pas un lot illisible à dépasser.
        if count == 0 {
            return Ok(None);
        }
        // Tous les handles rendus sont possédés avant le premier rendu : une erreur sur l'un
        // ferme les autres.
        let events: Vec<Owned<EVT_HANDLE>> = raw[..count]
            .iter()
            // SAFETY : handles d'événements rendus par EvtNext, possédés par nous seuls.
            .map(|&h| unsafe { Owned::new(EVT_HANDLE(h)) })
            .collect();

        // Un événement illisible ne fait jamais échouer la page (#104) : il est rendu dégradé ou
        // ignoré (`decode_event`), et les autres suivent. Un lot sans rien de lisible est rendu vide :
        // seul `ERROR_NO_MORE_ITEMS` vaut la fin du journal.
        let mut records = Vec::with_capacity(events.len());
        for event in &events {
            let Some(mut record) = decode_event(render_xml(**event)) else {
                continue;
            };
            if record.channel.is_empty() {
                record.channel.clone_from(&self.channel);
            }
            record.message = self.format_message(&record.provider, **event);
            records.push(record);
        }
        Ok(Some(records))
    }
}

impl QuerySource {
    /// Message formaté d'un événement ; `None` si le fournisseur n'a pas de métadonnées ou de
    /// message sur ce poste, ou si le message est illisible (l'événement reste dans la page, #104).
    fn format_message(&mut self, provider: &str, event: EVT_HANDLE) -> Option<String> {
        if !self.publishers.contains_key(provider) {
            // Des métadonnées illisibles valent leur absence, pour toute la page.
            let metadata = open_publisher(provider).unwrap_or_else(|error| {
                tracing::warn!(provider, %error, "métadonnées du fournisseur illisibles");
                None
            });
            self.publishers.insert(provider.to_owned(), metadata);
        }
        match self.publishers.get(provider) {
            Some(Some(metadata)) => {
                format_event_message(**metadata, event).unwrap_or_else(|error| {
                    tracing::warn!(provider, %error, "message de l'événement illisible");
                    None
                })
            }
            _ => None,
        }
    }
}

/// Ouvre les métadonnées d'un fournisseur ; `None` s'il n'en publie pas sur ce poste.
fn open_publisher(provider: &str) -> Result<Option<Owned<EVT_HANDLE>>, EventLogError> {
    // SAFETY : chaîne HSTRING vivante pendant l'appel ; chemin de fichier journal nul (fournisseur
    // installé) ; locale 0 = langue du thread.
    let opened =
        unsafe { EvtOpenPublisherMetadata(None, &HSTRING::from(provider), PCWSTR::null(), 0, 0) };
    match opened {
        // SAFETY : handle valide rendu par EvtOpenPublisherMetadata, possédé par nous seuls.
        Ok(handle) => Ok(Some(unsafe { Owned::new(handle) })),
        Err(error) => match WIN32_ERROR::from_error(&error) {
            Some(ERROR_EVT_PUBLISHER_METADATA_NOT_FOUND | ERROR_FILE_NOT_FOUND) => Ok(None),
            _ => Err(map_error("EvtOpenPublisherMetadata", provider, &error)),
        },
    }
}

/// Rend un événement en XML (`EvtRenderEventXml`).
fn render_xml(event: EVT_HANDLE) -> Result<String, EventLogError> {
    let flags = EvtRenderEventXml.0;
    let mut used_bytes = 0u32;
    let mut property_count = 0u32;
    // Premier appel sans tampon : le système rend la taille nécessaire, en octets.
    // SAFETY : tampon absent et taille nulle ; les sorties sont des entiers locaux.
    let sizing = unsafe {
        EvtRender(
            None,
            event,
            flags,
            0,
            None,
            &mut used_bytes,
            &mut property_count,
        )
    };
    match sizing {
        Ok(()) => return Ok(String::new()),
        Err(error) if WIN32_ERROR::from_error(&error) == Some(ERROR_INSUFFICIENT_BUFFER) => {}
        Err(error) => return Err(map_error("EvtRender", "", &error)),
    }

    let mut buffer = vec![0u16; (used_bytes as usize).div_ceil(2)];
    let size_bytes = u32::try_from(buffer.len() * 2).unwrap_or(u32::MAX);
    // SAFETY : `buffer` fait `size_bytes` octets et vit pendant l'appel.
    unsafe {
        EvtRender(
            None,
            event,
            flags,
            size_bytes,
            Some(buffer.as_mut_ptr().cast()),
            &mut used_bytes,
            &mut property_count,
        )
    }
    .map_err(|e| map_error("EvtRender", "", &e))?;

    let written = (used_bytes as usize / 2).min(buffer.len());
    Ok(utf16_to_string(&buffer[..written]))
}

/// Formate le message d'un événement (`EvtFormatMessageEvent`).
fn format_event_message(
    metadata: EVT_HANDLE,
    event: EVT_HANDLE,
) -> Result<Option<String>, EventLogError> {
    let flags = EvtFormatMessageEvent.0;
    let mut used_chars = 0u32;
    // Premier appel sans tampon : le système rend la taille nécessaire, en caractères UTF-16.
    // SAFETY : tampon absent ; la sortie est un entier local.
    let sizing = unsafe {
        EvtFormatMessage(
            Some(metadata),
            Some(event),
            0,
            None,
            flags,
            None,
            &mut used_chars,
        )
    };
    match sizing {
        Ok(()) => return Ok(None),
        Err(error) => match WIN32_ERROR::from_error(&error) {
            Some(ERROR_INSUFFICIENT_BUFFER) => {}
            Some(code) if message_absent(code) => return Ok(None),
            _ => return Err(map_error("EvtFormatMessage", "", &error)),
        },
    }

    let mut buffer = vec![0u16; used_chars as usize];
    // SAFETY : `buffer` est un tampon valide de la taille annoncée, vivant pendant l'appel.
    let filled = unsafe {
        EvtFormatMessage(
            Some(metadata),
            Some(event),
            0,
            None,
            flags,
            Some(&mut buffer),
            &mut used_chars,
        )
    };
    if let Err(error) = filled {
        match WIN32_ERROR::from_error(&error) {
            // Insertion non résolue : le système rend quand même le texte, avec ses `%n` bruts.
            Some(ERROR_EVT_UNRESOLVED_VALUE_INSERT) => {}
            Some(code) if message_absent(code) => return Ok(None),
            _ => return Err(map_error("EvtFormatMessage", "", &error)),
        }
    }
    let written = (used_chars as usize).min(buffer.len());
    let message = utf16_to_string(&buffer[..written]);
    let message = message.trim_end().to_owned();
    Ok((!message.is_empty()).then_some(message))
}

/// Codes qui signifient « pas de message pour cet événement sur ce poste ».
fn message_absent(code: WIN32_ERROR) -> bool {
    matches!(
        code,
        ERROR_EVT_MESSAGE_NOT_FOUND
            | ERROR_EVT_MESSAGE_ID_NOT_FOUND
            | ERROR_EVT_MESSAGE_LOCALE_NOT_FOUND
            | ERROR_EVT_PUBLISHER_METADATA_NOT_FOUND
            | ERROR_MUI_FILE_NOT_FOUND
            | ERROR_RESOURCE_TYPE_NOT_FOUND
            | ERROR_FILE_NOT_FOUND
    )
}

/// Chaîne UTF-16 rendue par le système, sans ses zéros terminaux. Un demi-codet isolé (qu'une
/// chaîne d'événement peut contenir) devient U+FFFD au lieu de rendre l'événement illisible (#104).
fn utf16_to_string(units: &[u16]) -> String {
    let end = units.iter().rposition(|&u| u != 0).map_or(0, |i| i + 1);
    String::from_utf16_lossy(&units[..end])
}

/// Traduit une erreur Win32 en erreur typée et portable ([`EventLogError::from_win32`]).
fn map_error(call: &'static str, subject: &str, error: &windows::core::Error) -> EventLogError {
    EventLogError::from_win32(
        call,
        subject,
        WIN32_ERROR::from_error(error).map(|code| code.0),
        error.code().0 as u32,
        error.message(),
    )
}
