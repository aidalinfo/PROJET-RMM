//! Dépôt de paquets (lot 5) : paquets, versions, fichiers et quota par organisation.
//!
//! Le fichier d'une version MSI, EXE, `.deb` ou `.rpm` vit sur disque ([`crate::store::PackageStore`]) ; la base
//! n'en garde que l'empreinte SHA-256, la taille et le nom d'origine. Une version winget n'a pas de
//! fichier (ADR 0005). Le **retrait** d'un paquet ou d'une version est logique : les déploiements
//! passés gardent leur référence et leur copie du nom, de la version et de l'empreinte (critère 6).

use rmm_protocol::handshake::OsFamily;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::{PackageId, PackageVersionId};
use crate::page::{Page, PageRequest};
use crate::repo::clean_name;
use crate::scope::{OrgId, OrgScope};
use crate::store::{PackageStore, StoreError, StoredFile, sha256_hex};

/// Espace des verrous consultatifs Postgres des fichiers de paquets (« RMMF ») : premier des deux
/// entiers de `pg_advisory_xact_lock(int, int)`, dont l'espace ne recoupe pas celui des verrous à
/// une clé (quota par organisation).
const PACKAGE_FILE_LOCK_SPACE: i32 = 0x524d_4d46;

/// Clé du verrou consultatif d'un fichier de contenu : (espace, 32 premiers bits de l'empreinte).
/// Deux empreintes qui partagent ces 32 bits partagent le verrou : sans autre effet qu'une attente.
pub fn package_file_lock_key(sha256: &[u8; 32]) -> (i32, i32) {
    let prefix = [sha256[0], sha256[1], sha256[2], sha256[3]];
    (PACKAGE_FILE_LOCK_SPACE, i32::from_be_bytes(prefix))
}

/// Prend, dans la transaction, le verrou du fichier de contenu `sha256` : il sérialise le dépôt
/// d'une version qui cite ce contenu et la suppression du fichier devenu orphelin.
pub(crate) async fn lock_package_file(
    conn: &mut sqlx::PgConnection,
    sha256: &[u8; 32],
) -> Result<()> {
    let (space, key) = package_file_lock_key(sha256);
    sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
        .bind(space)
        .bind(key)
        .execute(conn)
        .await?;
    Ok(())
}

/// Échec de la suppression d'un fichier de paquet orphelin.
#[derive(Debug, thiserror::Error)]
pub enum OrphanRemovalError {
    #[error(transparent)]
    Database(#[from] Error),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Délai d'installation par défaut d'une version.
pub const DEFAULT_TIMEOUT_SECS: u32 = 3600;
/// Délai d'installation maximal.
pub const MAX_TIMEOUT_SECS: u32 = 6 * 3600;
/// Nombre maximal d'arguments d'installeur.
pub const MAX_ARGS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    /// Windows Installer (`msiexec /i … /qn /norestart`).
    Msi,
    /// Installeur exécutable silencieux, avec ses arguments.
    Exe,
    /// Gestionnaire winget, par identifiant exact (ADR 0005).
    Winget,
    /// Paquet Debian (`apt-get install`, agent Linux : Debian, Ubuntu).
    Deb,
    /// Paquet RPM (`dnf install`, agent Linux : Rocky Linux, AlmaLinux).
    Rpm,
}

impl PackageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Msi => "msi",
            Self::Exe => "exe",
            Self::Winget => "winget",
            Self::Deb => "deb",
            Self::Rpm => "rpm",
        }
    }

    pub(crate) fn parse(value: &str) -> Result<Self> {
        match value {
            "msi" => Ok(Self::Msi),
            "exe" => Ok(Self::Exe),
            "winget" => Ok(Self::Winget),
            "deb" => Ok(Self::Deb),
            "rpm" => Ok(Self::Rpm),
            other => Err(unexpected("package_versions.kind", other)),
        }
    }

    /// Ce type d'installation demande-t-il un fichier du dépôt ?
    pub fn needs_file(self) -> bool {
        !matches!(self, Self::Winget)
    }

    /// Système des machines qui savent installer ce type de paquet.
    pub fn os_family(self) -> OsFamily {
        match self {
            Self::Msi | Self::Exe | Self::Winget => OsFamily::Windows,
            Self::Deb | Self::Rpm => OsFamily::Linux,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub id: PackageId,
    pub name: String,
    pub description: String,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub retired_at: Option<OffsetDateTime>,
}

/// Fichier d'une version, tel qu'enregistré.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageFile {
    pub file_name: String,
    pub sha256: [u8; 32],
    pub size: u64,
    pub uploaded_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageVersion {
    pub id: PackageVersionId,
    pub package_id: PackageId,
    pub version: String,
    pub kind: PackageKind,
    pub install_args: Vec<String>,
    pub success_exit_codes: Vec<i32>,
    pub timeout_secs: u32,
    pub winget_id: Option<String>,
    pub winget_version: Option<String>,
    /// Source winget précisée (ex. `msstore`) ; absente : l'agent prend `winget` (ADR 0005).
    pub winget_source: Option<String>,
    pub file: Option<PackageFile>,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub retired_at: Option<OffsetDateTime>,
}

impl PackageVersion {
    /// Paramètres d'exécution de la version, tels que l'agent les recevra (S8) : écrits dans
    /// l'audit à la création, avant et après chaque correction, et à chaque relance d'un
    /// déploiement, pour qu'on sache toujours ce qui a été exécuté.
    pub(crate) fn execution_settings(&self) -> serde_json::Value {
        json!({
            "version": self.version,
            "install_args": self.install_args,
            "success_exit_codes": self.success_exit_codes,
            "timeout_secs": self.timeout_secs,
            "winget_id": self.winget_id,
            "winget_version": self.winget_version,
            "winget_source": self.winget_source,
        })
    }

    /// La version est-elle installable (fichier déposé si son type en demande un, non retirée) ?
    pub fn is_ready(&self) -> bool {
        self.retired_at.is_none() && (!self.kind.needs_file() || self.file.is_some())
    }
}

#[derive(Debug, Clone)]
pub struct NewPackage {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Default)]
pub struct PackageUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewPackageVersion {
    pub version: String,
    pub kind: PackageKind,
    pub install_args: Vec<String>,
    /// Vide : 0 et 3010 (succès, redémarrage requis).
    pub success_exit_codes: Vec<i32>,
    pub timeout_secs: Option<u32>,
    pub winget_id: Option<String>,
    pub winget_version: Option<String>,
    /// Source winget (`--source`), ex. `msstore` ; absente : `winget` (ADR 0005).
    pub winget_source: Option<String>,
}

/// Correction d'une version (arguments, codes de succès, délai, libellé, identifiant winget) : tous
/// les champs sont remplacés. Le type ne change pas : un autre type, c'est une autre version.
#[derive(Debug, Clone)]
pub struct PackageVersionUpdate {
    pub version: String,
    pub install_args: Vec<String>,
    /// Vide : 0 et 3010 (succès, redémarrage requis).
    pub success_exit_codes: Vec<i32>,
    pub timeout_secs: Option<u32>,
    pub winget_id: Option<String>,
    pub winget_version: Option<String>,
    pub winget_source: Option<String>,
}

#[derive(sqlx::FromRow)]
struct PackageRow {
    id: Uuid,
    name: String,
    description: String,
    created_by: String,
    created_at: OffsetDateTime,
    retired_at: Option<OffsetDateTime>,
}

impl From<PackageRow> for Package {
    fn from(row: PackageRow) -> Self {
        Self {
            id: PackageId(row.id),
            name: row.name,
            description: row.description,
            created_by: row.created_by,
            created_at: row.created_at,
            retired_at: row.retired_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct VersionRow {
    id: Uuid,
    package_id: Uuid,
    version: String,
    kind: String,
    install_args: Vec<String>,
    success_exit_codes: Vec<i32>,
    timeout_secs: i32,
    winget_id: Option<String>,
    winget_version: Option<String>,
    winget_source: Option<String>,
    file_name: Option<String>,
    sha256: Option<Vec<u8>>,
    size_bytes: Option<i64>,
    uploaded_at: Option<OffsetDateTime>,
    created_by: String,
    created_at: OffsetDateTime,
    retired_at: Option<OffsetDateTime>,
}

pub(crate) fn sha256_from_db(column: &str, bytes: &[u8]) -> Result<[u8; 32]> {
    bytes
        .try_into()
        .map_err(|_| unexpected(column, "longueur ≠ 32"))
}

impl TryFrom<VersionRow> for PackageVersion {
    type Error = Error;

    fn try_from(row: VersionRow) -> Result<Self> {
        let file = match (row.file_name, row.sha256, row.size_bytes, row.uploaded_at) {
            (Some(file_name), Some(sha256), Some(size), Some(uploaded_at)) => Some(PackageFile {
                file_name,
                sha256: sha256_from_db("package_versions.sha256", &sha256)?,
                size: u64::try_from(size).unwrap_or(0),
                uploaded_at,
            }),
            _ => None,
        };
        Ok(Self {
            id: PackageVersionId(row.id),
            package_id: PackageId(row.package_id),
            version: row.version,
            kind: PackageKind::parse(&row.kind)?,
            install_args: row.install_args,
            success_exit_codes: row.success_exit_codes,
            timeout_secs: u32::try_from(row.timeout_secs).unwrap_or(0),
            winget_id: row.winget_id,
            winget_version: row.winget_version,
            winget_source: row.winget_source,
            file,
            created_by: row.created_by,
            created_at: row.created_at,
            retired_at: row.retired_at,
        })
    }
}

const PACKAGE_COLUMNS: &str = "id, name, description, created_by, created_at, retired_at";
const VERSION_COLUMNS: &str = "id, package_id, version, kind, install_args, success_exit_codes, \
     timeout_secs, winget_id, winget_version, winget_source, file_name, sha256, size_bytes, \
     uploaded_at, created_by, created_at, retired_at";

fn check_description(text: &str) -> Result<String> {
    let text = text.trim();
    if text.chars().count() > 2000 {
        return Err(Error::Invalid(
            "description : 2000 caractères au plus".into(),
        ));
    }
    Ok(text.to_owned())
}

/// Texte court saisi (version, identifiant winget, argument) : imprimable, borné.
fn check_short(kind: &str, value: &str, max: usize) -> Result<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(Error::Invalid(format!(
            "{kind} : 1 à {max} caractères imprimables attendus"
        )));
    }
    Ok(value.to_owned())
}

/// Nom d'origine d'un fichier déposé : sans chemin ni caractère de contrôle.
pub fn clean_file_name(value: &str) -> Result<String> {
    let name = check_short("nom de fichier", value, 255)?;
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err(Error::Invalid(
            "nom de fichier : sans séparateur de chemin".into(),
        ));
    }
    Ok(name)
}

fn check_version_request(request: &NewPackageVersion) -> Result<NewPackageVersion> {
    let version = check_short("version", &request.version, 100)?;
    if request.install_args.len() > MAX_ARGS {
        return Err(Error::Invalid(format!(
            "{MAX_ARGS} arguments d'installation au plus"
        )));
    }
    let install_args = request
        .install_args
        .iter()
        .map(|arg| {
            if arg.chars().count() > 1000 || arg.chars().any(char::is_control) {
                Err(Error::Invalid(
                    "argument d'installation : 1000 caractères imprimables au plus".into(),
                ))
            } else {
                Ok(arg.clone())
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let success_exit_codes = if request.success_exit_codes.is_empty() {
        vec![0, rmm_protocol::package::REBOOT_REQUIRED_EXIT_CODE]
    } else if request.success_exit_codes.len() > 16 {
        return Err(Error::Invalid("16 codes de succès au plus".into()));
    } else {
        request.success_exit_codes.clone()
    };
    let timeout_secs = request.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS);
    if timeout_secs == 0 || timeout_secs > MAX_TIMEOUT_SECS {
        return Err(Error::Invalid(format!(
            "délai d'installation : de 1 à {MAX_TIMEOUT_SECS} secondes"
        )));
    }
    let (winget_id, winget_version, winget_source) = match request.kind {
        PackageKind::Winget => {
            let id = request
                .winget_id
                .as_deref()
                .ok_or_else(|| Error::Invalid("winget : identifiant de paquet requis".into()))?;
            let id = check_short("identifiant winget", id, 200)?;
            if id.contains(char::is_whitespace) {
                return Err(Error::Invalid(
                    "identifiant winget : sans espace (identifiant exact, ex. 7zip.7zip)".into(),
                ));
            }
            let version = request
                .winget_version
                .as_deref()
                .map(|v| check_short("version winget", v, 100))
                .transpose()?;
            let source = request
                .winget_source
                .as_deref()
                .map(check_winget_source)
                .transpose()?
                .flatten();
            (Some(id), version, source)
        }
        PackageKind::Msi | PackageKind::Exe | PackageKind::Deb | PackageKind::Rpm => {
            if request.winget_id.is_some()
                || request.winget_version.is_some()
                || request.winget_source.is_some()
            {
                return Err(Error::Invalid(
                    "identifiant winget réservé aux paquets winget".into(),
                ));
            }
            (None, None, None)
        }
    };
    Ok(NewPackageVersion {
        version,
        kind: request.kind,
        install_args,
        success_exit_codes,
        timeout_secs: Some(timeout_secs),
        winget_id,
        winget_version,
        winget_source,
    })
}

/// Source winget saisie : vide (ou blancs seuls) vaut « non précisée », sinon un seul mot, sans tiret
/// initial (il deviendrait une option de winget), ex. `msstore`.
fn check_winget_source(value: &str) -> Result<Option<String>> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    let source = check_short("source winget", value, 100)?;
    if source.starts_with('-') || source.contains(char::is_whitespace) || source.contains('"') {
        return Err(Error::Invalid(
            "source winget : un seul mot, sans espace ni tiret initial (ex. msstore)".into(),
        ));
    }
    Ok(Some(source))
}

impl Database {
    pub async fn create_package(&self, scope: &OrgScope, request: NewPackage) -> Result<Package> {
        let name = clean_name("nom du paquet", &request.name)?;
        let description = check_description(&request.description)?;
        let mut tx = self.begin_write(scope).await?;
        let row: PackageRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.packages (id, organization_id, name, description, created_by) \
             VALUES ($1, $2, $3, $4, $5) RETURNING {PACKAGE_COLUMNS}"
        ))
        .bind(PackageId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(&name)
        .bind(&description)
        .bind(scope.actor().id())
        .fetch_one(tx.conn())
        .await?;
        let package = Package::from(row);
        tx.commit(
            AuditEvent::new("package.create")
                .target("package", package.id)
                .details(json!({ "name": package.name })),
        )
        .await?;
        Ok(package)
    }

    pub async fn get_package(&self, scope: &OrgScope, id: PackageId) -> Result<Package> {
        let row: PackageRow = sqlx::query_as(&format!(
            "SELECT {PACKAGE_COLUMNS} FROM rmm.packages WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        Ok(row.into())
    }

    /// Paquets de l'organisation, par nom ; les retirés seulement sur demande.
    pub async fn list_packages(
        &self,
        scope: &OrgScope,
        include_retired: bool,
        page: PageRequest,
    ) -> Result<Page<Package>> {
        let rows: Vec<PackageRow> = sqlx::query_as(&format!(
            "SELECT {PACKAGE_COLUMNS} FROM rmm.packages WHERE organization_id = $1 \
             AND ($2 OR retired_at IS NULL) ORDER BY lower(name), id LIMIT $3 OFFSET $4"
        ))
        .bind(scope.org_id().as_str())
        .bind(include_retired)
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        Ok(page.into_page(rows.into_iter().map(Into::into).collect()))
    }

    /// Renomme ou redécrit un paquet encore au dépôt.
    pub async fn update_package(
        &self,
        scope: &OrgScope,
        id: PackageId,
        update: PackageUpdate,
    ) -> Result<Package> {
        let name = update
            .name
            .as_deref()
            .map(|n| clean_name("nom du paquet", n))
            .transpose()?;
        let description = update
            .description
            .as_deref()
            .map(check_description)
            .transpose()?;
        let mut tx = self.begin_write(scope).await?;
        let row: PackageRow = sqlx::query_as(&format!(
            "UPDATE rmm.packages SET name = COALESCE($3, name), \
             description = COALESCE($4, description) \
             WHERE organization_id = $1 AND id = $2 AND retired_at IS NULL \
             RETURNING {PACKAGE_COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(name.as_deref())
        .bind(description.as_deref())
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let package = Package::from(row);
        tx.commit(
            AuditEvent::new("package.update")
                .target("package", package.id)
                .details(json!({ "name": package.name })),
        )
        .await?;
        Ok(package)
    }

    /// Retire un paquet et ses versions du dépôt (suppression logique, critère 6). Refusé tant
    /// qu'un déploiement actif l'utilise. Rend les empreintes des fichiers retirés : à supprimer du
    /// disque si plus rien ne les cite ([`Database::package_file_in_use`]).
    pub async fn retire_package(&self, scope: &OrgScope, id: PackageId) -> Result<Vec<[u8; 32]>> {
        let mut tx = self.begin_write(scope).await?;
        let name: Option<String> = sqlx::query_scalar(
            "SELECT name FROM rmm.packages WHERE organization_id = $1 AND id = $2 \
             AND retired_at IS NULL FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let name = name.ok_or(Error::NotFound)?;
        let active: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM rmm.deployments d JOIN rmm.package_versions v \
               ON v.organization_id = d.organization_id AND v.id = d.package_version_id \
             WHERE d.organization_id = $1 AND v.package_id = $2 \
             AND d.status IN ('scheduled', 'running') LIMIT 1",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        if active.is_some() {
            return Err(Error::Conflict(
                "un déploiement actif utilise ce paquet : annulez-le d'abord",
            ));
        }
        let files: Vec<Vec<u8>> = sqlx::query_scalar::<_, Option<Vec<u8>>>(
            "UPDATE rmm.package_versions SET retired_at = now() \
             WHERE organization_id = $1 AND package_id = $2 AND retired_at IS NULL \
             RETURNING sha256",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_all(tx.conn())
        .await?
        .into_iter()
        .flatten()
        .collect();
        sqlx::query(
            "UPDATE rmm.packages SET retired_at = now() WHERE organization_id = $1 AND id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        let files = files
            .iter()
            .map(|f| sha256_from_db("package_versions.sha256", f))
            .collect::<Result<Vec<_>>>()?;
        tx.commit(
            AuditEvent::new("package.retire")
                .target("package", id)
                .details(json!({
                    "name": name,
                    "files": files.iter().map(sha256_hex).collect::<Vec<_>>(),
                })),
        )
        .await?;
        Ok(files)
    }

    /// Ajoute une version à un paquet encore au dépôt. Une version à fichier n'est installable
    /// qu'une fois son fichier déposé ([`Database::attach_package_file`]).
    pub async fn create_package_version(
        &self,
        scope: &OrgScope,
        package: PackageId,
        request: NewPackageVersion,
    ) -> Result<PackageVersion> {
        let request = check_version_request(&request)?;
        let mut tx = self.begin_write(scope).await?;
        let known: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM rmm.packages WHERE organization_id = $1 AND id = $2 \
             AND retired_at IS NULL",
        )
        .bind(scope.org_id().as_str())
        .bind(package.0)
        .fetch_optional(tx.conn())
        .await?;
        if known.is_none() {
            return Err(Error::NotFound);
        }
        let row: VersionRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.package_versions (id, organization_id, package_id, version, kind, \
             install_args, success_exit_codes, timeout_secs, winget_id, winget_version, \
             winget_source, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             RETURNING {VERSION_COLUMNS}"
        ))
        .bind(PackageVersionId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(package.0)
        .bind(&request.version)
        .bind(request.kind.as_str())
        .bind(&request.install_args)
        .bind(&request.success_exit_codes)
        .bind(i32::try_from(request.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS)).unwrap_or(1))
        .bind(request.winget_id.as_deref())
        .bind(request.winget_version.as_deref())
        .bind(request.winget_source.as_deref())
        .bind(scope.actor().id())
        .fetch_one(tx.conn())
        .await?;
        let version = PackageVersion::try_from(row)?;
        tx.commit(
            AuditEvent::new("package_version.create")
                .target("package_version", version.id)
                .details(with_settings(
                    json!({ "package_id": package, "kind": version.kind.as_str() }),
                    &version,
                )),
        )
        .await?;
        Ok(version)
    }

    /// Corrige une version encore au dépôt (mêmes règles qu'à la création ; type et fichier
    /// inchangés). Refusé tant qu'un déploiement actif l'utilise : le planificateur lit arguments et
    /// codes de succès à chaque envoi, une installation en cours ne doit pas changer en route.
    pub async fn update_package_version(
        &self,
        scope: &OrgScope,
        id: PackageVersionId,
        update: PackageVersionUpdate,
    ) -> Result<PackageVersion> {
        let mut tx = self.begin_write(scope).await?;
        let previous: Option<VersionRow> = sqlx::query_as(&format!(
            "SELECT {VERSION_COLUMNS} FROM rmm.package_versions \
             WHERE organization_id = $1 AND id = $2 AND retired_at IS NULL FOR UPDATE"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let previous = PackageVersion::try_from(previous.ok_or(Error::NotFound)?)?;
        let request = check_version_request(&NewPackageVersion {
            version: update.version,
            kind: previous.kind,
            install_args: update.install_args,
            success_exit_codes: update.success_exit_codes,
            timeout_secs: update.timeout_secs,
            winget_id: update.winget_id,
            winget_version: update.winget_version,
            winget_source: update.winget_source,
        })?;
        let active: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM rmm.deployments WHERE organization_id = $1 \
             AND package_version_id = $2 AND status IN ('scheduled', 'running') LIMIT 1",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        if active.is_some() {
            return Err(Error::Conflict(
                "un déploiement actif utilise cette version : annulez-le d'abord",
            ));
        }
        let row: VersionRow = sqlx::query_as(&format!(
            "UPDATE rmm.package_versions SET version = $3, install_args = $4, \
             success_exit_codes = $5, timeout_secs = $6, winget_id = $7, winget_version = $8, \
             winget_source = $9 WHERE organization_id = $1 AND id = $2 \
             RETURNING {VERSION_COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(&request.version)
        .bind(&request.install_args)
        .bind(&request.success_exit_codes)
        .bind(i32::try_from(request.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS)).unwrap_or(1))
        .bind(request.winget_id.as_deref())
        .bind(request.winget_version.as_deref())
        .bind(request.winget_source.as_deref())
        .fetch_one(tx.conn())
        .await?;
        let version = PackageVersion::try_from(row)?;
        tx.commit(
            AuditEvent::new("package_version.update")
                .target("package_version", version.id)
                .details(with_settings(
                    json!({
                        "package_id": version.package_id,
                        "kind": version.kind.as_str(),
                        "previous": previous.execution_settings(),
                    }),
                    &version,
                )),
        )
        .await?;
        Ok(version)
    }

    pub async fn get_package_version(
        &self,
        scope: &OrgScope,
        id: PackageVersionId,
    ) -> Result<PackageVersion> {
        let row: VersionRow = sqlx::query_as(&format!(
            "SELECT {VERSION_COLUMNS} FROM rmm.package_versions \
             WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    /// Versions d'un paquet, des plus récentes aux plus anciennes (retirées comprises).
    pub async fn list_package_versions(
        &self,
        scope: &OrgScope,
        package: PackageId,
        page: PageRequest,
    ) -> Result<Page<PackageVersion>> {
        let rows: Vec<VersionRow> = sqlx::query_as(&format!(
            "SELECT {VERSION_COLUMNS} FROM rmm.package_versions \
             WHERE organization_id = $1 AND package_id = $2 \
             ORDER BY created_at DESC, id LIMIT $3 OFFSET $4"
        ))
        .bind(scope.org_id().as_str())
        .bind(package.0)
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let versions = rows
            .into_iter()
            .map(PackageVersion::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(versions))
    }

    /// Octets occupés par les fichiers des versions encore au dépôt de l'organisation (quota).
    pub async fn package_bytes_used(&self, scope: &OrgScope) -> Result<u64> {
        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(size_bytes), 0)::bigint FROM rmm.package_versions \
             WHERE organization_id = $1 AND retired_at IS NULL",
        )
        .bind(scope.org_id().as_str())
        .fetch_one(self.pool())
        .await?;
        Ok(u64::try_from(used).unwrap_or(0))
    }

    /// Enregistre le fichier déposé d'une version à fichier (MSI, EXE, `.deb`, `.rpm`). Le quota de l'organisation
    /// (`quota_bytes`) est vérifié dans la transaction. Une version n'a qu'un fichier : le
    /// remplacer, c'est créer une nouvelle version.
    pub async fn attach_package_file(
        &self,
        scope: &OrgScope,
        id: PackageVersionId,
        file_name: &str,
        file: StoredFile,
        quota_bytes: u64,
    ) -> Result<PackageVersion> {
        let file_name = clean_file_name(file_name)?;
        let mut tx = self.begin_write(scope).await?;
        // Sérialise les dépôts d'une organisation : le quota se vérifie sans course.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("rmm.package_quota:{}", scope.org_id().as_str()))
            .execute(tx.conn())
            .await?;
        // Puis le contenu : une suppression d'orphelin du même contenu (autre organisation) attend
        // que cette version soit enregistrée, ou l'a déjà finie (le fichier est alors rangé de
        // nouveau après l'enregistrement : `SealedUpload::place`).
        lock_package_file(tx.conn(), &file.sha256).await?;
        let current: Option<(String, Option<Vec<u8>>, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT kind, sha256, retired_at FROM rmm.package_versions \
             WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let (kind, sha256, retired_at) = current.ok_or(Error::NotFound)?;
        if retired_at.is_some() {
            return Err(Error::NotFound);
        }
        if !PackageKind::parse(&kind)?.needs_file() {
            return Err(Error::Invalid(
                "une version winget n'a pas de fichier".into(),
            ));
        }
        if sha256.is_some() {
            return Err(Error::Conflict(
                "cette version a déjà son fichier : créez une nouvelle version",
            ));
        }
        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(size_bytes), 0)::bigint FROM rmm.package_versions \
             WHERE organization_id = $1 AND retired_at IS NULL",
        )
        .bind(scope.org_id().as_str())
        .fetch_one(tx.conn())
        .await?;
        let used = u64::try_from(used).unwrap_or(0);
        if used.saturating_add(file.size) > quota_bytes {
            return Err(Error::Conflict("quota du dépôt de paquets dépassé"));
        }
        let row: VersionRow = sqlx::query_as(&format!(
            "UPDATE rmm.package_versions SET file_name = $3, sha256 = $4, size_bytes = $5, \
             uploaded_at = now() WHERE organization_id = $1 AND id = $2 \
             RETURNING {VERSION_COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(&file_name)
        .bind(file.sha256.as_slice())
        .bind(i64::try_from(file.size).unwrap_or(i64::MAX))
        .fetch_one(tx.conn())
        .await?;
        let version = PackageVersion::try_from(row)?;
        tx.commit(
            AuditEvent::new("package_version.upload")
                .target("package_version", version.id)
                .details(json!({
                    "file_name": file_name,
                    "sha256": sha256_hex(&file.sha256),
                    "size": file.size,
                })),
        )
        .await?;
        Ok(version)
    }

    /// Retire une version (suppression logique). Refusé tant qu'un déploiement actif l'utilise.
    /// Rend l'empreinte de son fichier, à supprimer du disque si plus rien ne la cite.
    pub async fn retire_package_version(
        &self,
        scope: &OrgScope,
        id: PackageVersionId,
    ) -> Result<Option<[u8; 32]>> {
        let mut tx = self.begin_write(scope).await?;
        let active: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM rmm.deployments WHERE organization_id = $1 \
             AND package_version_id = $2 AND status IN ('scheduled', 'running') LIMIT 1",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        if active.is_some() {
            return Err(Error::Conflict(
                "un déploiement actif utilise cette version : annulez-le d'abord",
            ));
        }
        let row: Option<(String, Option<Vec<u8>>)> = sqlx::query_as(
            "UPDATE rmm.package_versions SET retired_at = now() \
             WHERE organization_id = $1 AND id = $2 AND retired_at IS NULL \
             RETURNING version, sha256",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let (version, sha256) = row.ok_or(Error::NotFound)?;
        let sha256 = sha256
            .as_deref()
            .map(|s| sha256_from_db("package_versions.sha256", s))
            .transpose()?;
        tx.commit(
            AuditEvent::new("package_version.retire")
                .target("package_version", id)
                .details(json!({
                    "version": version,
                    "sha256": sha256.as_ref().map(sha256_hex),
                })),
        )
        .await?;
        Ok(sha256)
    }

    /// Maintenance système : supprime du dépôt `store` le fichier de contenu `sha256` si plus rien
    /// ne le cite ([`Database::package_file_in_use`]), sous le verrou consultatif de ce contenu
    /// ([`package_file_lock_key`]) tenu de la vérification jusqu'à la suppression : un dépôt
    /// concurrent du même contenu par une autre organisation ([`Database::attach_package_file`])
    /// passe avant (le fichier est alors cité, il reste) ou après (il range de nouveau le
    /// fichier). Rend `true` si le fichier a été supprimé. Ne rend aucune donnée d'organisation.
    pub async fn remove_package_file_if_unused(
        &self,
        store: &PackageStore,
        sha256: &[u8; 32],
    ) -> std::result::Result<bool, OrphanRemovalError> {
        let mut tx = self.pool().begin().await.map_err(Error::from)?;
        lock_package_file(&mut tx, sha256).await?;
        let used = file_in_use(&mut tx, sha256).await?;
        if !used {
            store.remove(sha256).await?;
        }
        tx.commit().await.map_err(Error::from)?;
        Ok(!used)
    }

    /// Maintenance système : un fichier de contenu `sha256` est-il encore cité par une version au
    /// dépôt ou par un déploiement actif, **toutes organisations confondues** (le fichier est
    /// partagé par contenu) ? Ne rend qu'un booléen, aucune donnée d'organisation.
    pub async fn package_file_in_use(&self, sha256: &[u8; 32]) -> Result<bool> {
        let mut conn = self.pool().acquire().await?;
        file_in_use(&mut conn, sha256).await
    }
}

/// Le contenu `sha256` est-il cité par une version au dépôt, un déploiement actif ou une version
/// d'agent publiée (mécanisme 7), toutes organisations confondues ?
async fn file_in_use(conn: &mut sqlx::PgConnection, sha256: &[u8; 32]) -> Result<bool> {
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM rmm.package_versions \
                        WHERE sha256 = $1 AND retired_at IS NULL) \
             OR EXISTS (SELECT 1 FROM rmm.deployments \
                        WHERE package_sha256 = $1 AND status IN ('scheduled', 'running')) \
             OR EXISTS (SELECT 1 FROM rmm.agent_releases \
                        WHERE sha256 = $1 AND retired_at IS NULL)",
    )
    .bind(sha256.as_slice())
    .fetch_one(conn)
    .await?;
    Ok(used)
}

/// Paramètres d'exécution actuels de la version `id` de l'organisation, dans la transaction de
/// l'appelant ([`PackageVersion::execution_settings`]) ; `None` si elle n'existe pas.
pub(crate) async fn execution_settings_of(
    conn: &mut sqlx::PgConnection,
    org: &OrgId,
    id: PackageVersionId,
) -> Result<Option<serde_json::Value>> {
    let row: Option<VersionRow> = sqlx::query_as(&format!(
        "SELECT {VERSION_COLUMNS} FROM rmm.package_versions WHERE organization_id = $1 AND id = $2"
    ))
    .bind(org.as_str())
    .bind(id.0)
    .fetch_optional(conn)
    .await?;
    row.map(|row| PackageVersion::try_from(row).map(|v| v.execution_settings()))
        .transpose()
}

/// `details` complété des paramètres d'exécution de `version` (clés au premier niveau).
fn with_settings(mut details: serde_json::Value, version: &PackageVersion) -> serde_json::Value {
    if let (Some(details), serde_json::Value::Object(settings)) =
        (details.as_object_mut(), version.execution_settings())
    {
        details.extend(settings);
    }
    details
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: PackageKind) -> NewPackageVersion {
        NewPackageVersion {
            version: " 1.0 ".into(),
            kind,
            install_args: Vec::new(),
            success_exit_codes: Vec::new(),
            timeout_secs: None,
            winget_id: None,
            winget_version: None,
            winget_source: None,
        }
    }

    #[test]
    fn une_version_prend_les_codes_de_succes_et_le_delai_par_defaut() {
        let checked = check_version_request(&request(PackageKind::Msi)).expect("valide");
        assert_eq!(checked.version, "1.0");
        assert_eq!(checked.success_exit_codes, vec![0, 3010]);
        assert_eq!(checked.timeout_secs, Some(DEFAULT_TIMEOUT_SECS));
    }

    #[test]
    fn winget_exige_un_identifiant_exact_et_lui_seul() {
        assert!(check_version_request(&request(PackageKind::Winget)).is_err());
        let ok = NewPackageVersion {
            winget_id: Some("7zip.7zip".into()),
            ..request(PackageKind::Winget)
        };
        assert!(check_version_request(&ok).is_ok());
        let spaced = NewPackageVersion {
            winget_id: Some("7zip 7zip".into()),
            ..request(PackageKind::Winget)
        };
        assert!(check_version_request(&spaced).is_err());
        let msi_with_id = NewPackageVersion {
            winget_id: Some("7zip.7zip".into()),
            ..request(PackageKind::Msi)
        };
        assert!(check_version_request(&msi_with_id).is_err());
    }

    #[test]
    fn la_source_winget_est_facultative_et_d_un_seul_mot() {
        let with = |source: &str| NewPackageVersion {
            winget_id: Some("9NBLGGH4NNS1".into()),
            winget_source: Some(source.into()),
            ..request(PackageKind::Winget)
        };
        let checked = check_version_request(&with(" msstore ")).expect("valide");
        assert_eq!(checked.winget_source.as_deref(), Some("msstore"));
        // Vide : non précisée, l'agent prendra `winget`.
        let checked = check_version_request(&with("  ")).expect("valide");
        assert_eq!(checked.winget_source, None);
        for bad in ["--force", "ms store", "a\"b", "a\nb"] {
            assert!(check_version_request(&with(bad)).is_err(), "{bad:?}");
        }
        let msi_with_source = NewPackageVersion {
            winget_source: Some("msstore".into()),
            ..request(PackageKind::Msi)
        };
        assert!(check_version_request(&msi_with_source).is_err());
    }

    #[test]
    fn deb_et_rpm_sont_des_fichiers_pour_linux() {
        for kind in [PackageKind::Deb, PackageKind::Rpm] {
            assert!(kind.needs_file());
            assert_eq!(kind.os_family(), OsFamily::Linux);
            assert_eq!(PackageKind::parse(kind.as_str()).ok(), Some(kind));
            assert!(check_version_request(&request(kind)).is_ok());
            let with_winget = NewPackageVersion {
                winget_id: Some("7zip.7zip".into()),
                ..request(kind)
            };
            assert!(check_version_request(&with_winget).is_err());
        }
        for kind in [PackageKind::Msi, PackageKind::Exe, PackageKind::Winget] {
            assert_eq!(kind.os_family(), OsFamily::Windows);
        }
    }

    #[test]
    fn le_verrou_d_un_fichier_depend_de_son_empreinte_seule() {
        let mut sha = [0u8; 32];
        sha[..4].copy_from_slice(&[0x80, 0, 0, 1]);
        assert_eq!(
            package_file_lock_key(&sha),
            (PACKAGE_FILE_LOCK_SPACE, i32::from_be_bytes([0x80, 0, 0, 1]))
        );
        let mut other = sha;
        other[31] = 0xff;
        assert_eq!(package_file_lock_key(&other), package_file_lock_key(&sha));
        other[0] = 0x7f;
        assert_ne!(package_file_lock_key(&other), package_file_lock_key(&sha));
    }

    #[test]
    fn un_nom_de_fichier_ne_porte_pas_de_chemin() {
        assert_eq!(clean_file_name(" setup.msi ").expect("valide"), "setup.msi");
        for bad in ["../x.msi", "C:\\x.exe", "a/b", "", "..", "a\nb"] {
            assert!(clean_file_name(bad).is_err(), "{bad:?}");
        }
    }
}
