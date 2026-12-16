use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    http::{header, HeaderValue, StatusCode},
    response::IntoResponse,
    routing::{get, patch, post},
    Json, Router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use kataan_core::title::title_from_id;

use crate::{state::AppState, watch::WatchStatus};

pub use error::{core_error, ApiError};
pub use write::{add_edge, create_document, remove_edge, replace_edges, update_document};

#[derive(Debug, Serialize, JsonSchema)]
pub struct HealthResponse {
    pub ok: bool,
    pub loaded: bool,
    pub read_only: bool,
    pub last_validation_ok: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct OkResponse {
    pub ok: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FoldersResponse {
    pub folders: Vec<FolderSummaryResponse>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FolderSummaryResponse {
    pub r#type: String,
    pub folder: String,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub document_count: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CanonicalFolderResponse {
    pub id: String,
    pub metadata: Option<kataan_core::document::DocumentMetadata>,
    pub markdown: Option<String>,
    pub folders: Vec<FolderChildResponse>,
    pub documents: Vec<FolderDocumentResponse>,
    pub files: Vec<FolderFileResponse>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FolderChildResponse {
    pub id: String,
    pub name: String,
    pub has_index: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FolderDocumentResponse {
    pub id: String,
    pub slug: String,
    pub markdown: String,
    pub toml: String,
    /// When the document last changed: `updated_at`, else `created_at`, else
    /// the later mtime of its markdown and sidecar. An instant comes as
    /// ISO-8601 UTC; a stored calendar day stays a bare `YYYY-MM-DD`. Absent
    /// only when none of those can be read.
    pub modified_at: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FolderFileResponse {
    pub name: String,
    pub path: String,
    pub extension: Option<String>,
    /// The file's mtime as ISO-8601 UTC, the plain-file counterpart of a
    /// document's `modified_at`. Copies that preserve mtimes carry it over.
    pub modified_at: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DocumentResponse {
    pub revision: String,
    pub id: String,
    pub type_folder: String,
    pub metadata: kataan_core::document::DocumentMetadata,
    pub markdown: String,
    pub html: String,
}

/// What the file route can do with a file, which decides how the client shows
/// it.
///
/// Typed rather than a `&'static str` because the web client switches on it:
/// a value it does not know renders as nothing, and the previous arrangement
/// let the server add one without the client's list of kinds being any the
/// wiser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    Html,
    Json,
    Text,
    Image,
    Pdf,
    /// Readable as bytes, but there is nothing useful to render.
    Unsupported,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FileResponse {
    pub path: String,
    pub name: String,
    pub extension: Option<String>,
    pub kind: FileKind,
    pub content: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct HighlightResponse {
    pub path: String,
    pub name: String,
    pub extension: Option<String>,
    pub language: String,
    pub html: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathQuery {
    pub path: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ValidateResponse {
    pub ok: bool,
    pub diagnostics: Vec<DiagnosticResponse>,
}

/// Just the theme, for routes that take their id from the path.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeQuery {
    pub theme: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeighborsQuery {
    pub id: String,
    pub predicate: Option<String>,
    #[serde(default)]
    pub direction: kataan_core::query::Direction,
}

/// `types` and `predicates` accept comma-separated lists; absent or empty means
/// no filter on that axis.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubgraphQuery {
    #[serde(default)]
    pub types: kataan_core::wire::Csv,
    #[serde(default)]
    pub predicates: kataan_core::wire::Csv,
    #[serde(default)]
    pub summary: bool,
    /// Lowers the node ceiling; omitted means `MAX_SUBGRAPH_NODES`.
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileQuery {
    pub path: String,
    pub theme: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DiagnosticResponse {
    pub severity: kataan_core::diagnostic::Severity,
    pub code: String,
    pub message: String,
    pub path: Option<String>,
}

impl From<&kataan_core::diagnostic::Diagnostic> for DiagnosticResponse {
    fn from(diagnostic: &kataan_core::diagnostic::Diagnostic) -> Self {
        Self {
            // Serialized by serde, not by `Debug`: the wire spelling of a
            // severity is now a property of the enum rather than of how it
            // happens to print.
            severity: diagnostic.severity,
            code: diagnostic.code.clone(),
            message: diagnostic.message.clone(),
            path: diagnostic.path.clone(),
        }
    }
}

fn reject_cross_site(headers: &HeaderMap) -> Result<(), ApiError> {
    if let Some(site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        if site != "same-origin" && site != "none" {
            return Err(ApiError::forbidden(format!(
                "cross-site `{site}` request refused"
            )));
        }
        return Ok(());
    }
    // Older browsers send `Origin` but not `Sec-Fetch-Site`. A request from a
    // real page always carries one of the two; a bare tool carries neither.
    if headers.contains_key(header::ORIGIN) {
        return Err(ApiError::forbidden(
            "cross-origin request refused".to_owned(),
        ));
    }
    Ok(())
}

// Gate the routes before extraction: a malformed write is still a write.
// Validation and the derived search cache do not modify vault files.
fn vault_writes(read_only: bool) -> Router<AppState> {
    let routes = Router::new()
        .route("/documents", post(create_document))
        .route("/documents/*id", patch(update_document))
        .route(
            "/edges",
            post(add_edge).delete(remove_edge).put(replace_edges),
        )
        .route("/rebuild-indexes", post(rebuild_indexes));
    if !read_only {
        return routes;
    }
    routes.route_layer(axum::middleware::from_fn(
        |_: axum::extract::Request, _: axum::middleware::Next| async {
            ApiError::forbidden("vault is read-only")
        },
    ))
}

pub fn router(state: AppState) -> Router {
    // The API owns the `/api` prefix in one place; unknown `/api/*` paths get a
    // 404 from this nested router rather than falling through to the UI shell.
    let api = Router::new()
        .route("/health", get(health))
        .route("/watch", get(watch_status))
        .route("/search", get(search))
        .route("/search/status", get(search_status))
        .route("/search/reindex", post(search_reindex))
        .route("/vault", get(vault))
        .route("/folders", get(folders))
        .route("/file", get(file_by_path))
        .route("/file/raw", get(raw_file_by_path))
        .route("/file/highlight", get(highlight_file_by_path))
        .route("/resolve-path", get(resolve_path))
        .route("/documents", get(documents))
        .route("/graph/neighbors", get(neighbors))
        .route("/graph/subgraph", get(subgraph))
        .route("/schema/:kind", get(schema))
        .route("/ontology", get(ontology))
        .route("/folders/*folder", get(folder))
        .route("/documents/*id", get(document))
        .route("/validate", post(validate))
        .merge(vault_writes(state.read_only))
        // Own the miss: an unknown /api/* path is a 404, not the SPA shell that
        // the outer fallback would otherwise serve (axum propagates it here).
        .fallback(|| async { StatusCode::NOT_FOUND });

    let app = Router::new().nest("/api", api).with_state(state);

    // In the default API-only build, make `/` explain why the UI is not here
    // instead of returning an opaque 404. The embedded-UI build owns `/` via the
    // SPA fallback below.
    #[cfg(not(feature = "embed-ui"))]
    let app = app.route("/", get(api_only_root));
    // With `--features embed-ui`, serve the embedded SPA for any non-API path.
    #[cfg(feature = "embed-ui")]
    let app = app.fallback(crate::ui::serve);

    app
}

#[cfg(not(feature = "embed-ui"))]
async fn api_only_root() -> &'static str {
    "Kataan API server is running.\n\nThis binary was built without the embedded web UI, so `/` is not the app.\nUse `/api/health` for the API, run `bun run dev:web` for the web UI (default http://127.0.0.1:3003), or build/install `kataan-server` with the `embed-ui` feature.\n"
}

/// Run blocking work on the blocking pool instead of an async worker thread.
///
/// Every handler below does synchronous filesystem I/O, and several also do
/// real CPU work — syntax highlighting a 10 MB file, walking and rewriting the
/// whole vault. On the async runtime that occupies a worker for the duration,
/// and tokio has one worker per core. A handful of concurrent highlight
/// requests could therefore stall *every* route, `/api/health` included, which
/// is the opposite of what a health check is for.
async fn blocking<T, F>(work: F) -> Result<T, ApiError>
where
    F: FnOnce() -> Result<T, ApiError> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        // The only ways this resolves to an error are a panic in the closure or
        // runtime shutdown. Neither is the caller's fault, so neither is a 4xx.
        Err(error) => Err(ApiError::from(anyhow::anyhow!(
            "request handler failed: {error}"
        ))),
    }
}

pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let loaded = state.vault.read().is_ok();
    let last_validation_ok = state.last_validation_ok.read().ok().and_then(|v| *v);
    Json(HealthResponse {
        ok: true,
        loaded,
        read_only: state.read_only,
        last_validation_ok,
    })
}

pub async fn watch_status(State(state): State<AppState>) -> Json<WatchStatus> {
    let status = state
        .watch
        .read()
        .map(|status| status.clone())
        .unwrap_or_default();
    Json(status)
}

pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<kataan_search::SearchQuery>,
) -> Result<Json<kataan_search::SearchView>, ApiError> {
    // SQLite is a blocking API however small the query.
    blocking(move || {
        let loaded = read_loaded_vault(&state)?;
        state
            .search
            .search_view(&query, false, Some(&loaded.type_registry))
            .map_err(|error| match error.downcast::<kataan_core::Error>() {
                Ok(core) => core_error(core),
                Err(other) => ApiError::from(other),
            })
    })
    .await
    .map(Json)
}

pub async fn search_status(
    State(state): State<AppState>,
) -> Result<Json<crate::freshness::SearchStatus>, ApiError> {
    blocking(move || {
        let index = kataan_search::SearchIndex::status_for_vault(state.vault_path.as_ref())
            .map_err(ApiError::from)?;
        Ok(state.freshness.status(index))
    })
    .await
    .map(Json)
}

pub async fn search_reindex(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<kataan_search::ReindexResponse>, ApiError> {
    reject_cross_site(&headers)?;
    // Reads a snapshot and rewrites the whole index from it, so it is sequenced
    // with writing like everything else: otherwise a write landing mid-reindex
    // has its own index refresh overwritten by this older snapshot, and the
    // document stays unsearchable until something writes again.
    blocking(move || {
        let _writer = state.lock_writes();
        // Do not republish stale metadata if this request beats the watcher.
        let result = (|| {
            state.reload().map_err(core_error)?;
            let loaded = read_loaded_vault(&state)?;
            state.search.reindex_loaded(&loaded).map_err(ApiError::from)
        })();
        state.freshness.rebuilt(result.is_ok());
        result
    })
    .await
    .map(Json)
}

pub async fn vault(
    State(state): State<AppState>,
) -> Result<Json<kataan_core::index::VaultConfig>, ApiError> {
    Ok(Json(read_loaded_vault(&state)?.index.clone()))
}

pub async fn folders(State(state): State<AppState>) -> Result<Json<FoldersResponse>, ApiError> {
    let loaded = read_loaded_vault(&state)?;
    let document_counts = document_counts_by_type_folder(&loaded);
    let mut folders = Vec::new();

    for (ty, folder) in &loaded.index.type_folders {
        let id = kataan_core::id::CanonicalId::parse(folder)
            .map_err(|source| ApiError::from(anyhow::anyhow!(source)))?;
        let record = loaded.documents.get(&id);
        folders.push(FolderSummaryResponse {
            r#type: ty.clone(),
            folder: folder.clone(),
            name: Some(
                record
                    .map(kataan_core::vault::DocumentRecord::title)
                    .unwrap_or_else(|| title_from_id(folder)),
            ),
            icon: loaded
                .type_registry
                .definitions
                .get(ty)
                .and_then(|definition| definition.icon.clone()),
            document_count: document_counts.get(folder).copied().unwrap_or(0),
        });
    }

    Ok(Json(FoldersResponse { folders }))
}

pub async fn folder(
    State(state): State<AppState>,
    Path(folder): Path<String>,
) -> Result<Json<CanonicalFolderResponse>, ApiError> {
    // `*folder`, not `:folder`: a folder id has as many segments as the folder
    // is deep, and `:folder` matched only the first — `books/mesopotamia` was
    // unreachable by path, which is why a second query-string spelling existed.
    blocking(move || canonical_folder_response(&state, &folder))
        .await
        .map(Json)
}

pub async fn file_by_path(
    State(state): State<AppState>,
    Query(query): Query<FileQuery>,
) -> Result<Json<FileResponse>, ApiError> {
    blocking(move || file_response(&state, &query.path))
        .await
        .map(Json)
}

pub async fn highlight_file_by_path(
    State(state): State<AppState>,
    Query(query): Query<FileQuery>,
) -> Result<Json<HighlightResponse>, ApiError> {
    // Reads up to 10 MB and tokenises it — the worst offender of the set.
    blocking(move || highlight_response(&state, &query.path, query.theme.as_deref()))
        .await
        .map(Json)
}

pub async fn raw_file_by_path(
    State(state): State<AppState>,
    Query(query): Query<FileQuery>,
) -> Result<axum::response::Response, ApiError> {
    // Reads up to 50 MB into memory.
    blocking(move || raw_file_response(&state, &query.path)).await
}

pub async fn resolve_path(
    State(state): State<AppState>,
    Query(query): Query<PathQuery>,
) -> Result<Json<kataan_core::vault::ResolvedDocument>, ApiError> {
    let loaded = read_loaded_vault(&state)?;
    let id = loaded
        .resolve_path(&query.path)
        .ok_or_else(|| {
            ApiError::not_found(format!(
                "path `{}` does not resolve to a document in this vault",
                query.path
            ))
        })?
        .clone();
    // The projection lives in core, so an agent and a browser get the same
    // answer to the same question.
    Ok(Json(loaded.resolved(&id)))
}

pub async fn documents(
    State(state): State<AppState>,
    Query(query): Query<kataan_core::query::DocumentQuery>,
) -> Result<Json<kataan_core::query::DocumentPage>, ApiError> {
    // Deserialized straight into the core type: `DocumentQuery`'s wire shape is
    // flat and its list fields accept `a,b`, so there is nothing left for an
    // adapter to translate — or to get wrong.
    //
    // `include=markdown` reads one file per matched document.
    blocking(move || {
        let loaded = read_loaded_vault(&state)?;
        kataan_core::query::documents(&loaded, &query).map_err(core_error)
    })
    .await
    .map(Json)
}

pub async fn neighbors(
    State(state): State<AppState>,
    Query(query): Query<NeighborsQuery>,
) -> Result<Json<kataan_core::query::Neighbors>, ApiError> {
    let loaded = read_loaded_vault(&state)?;
    let id = kataan_core::id::CanonicalId::parse(&query.id).map_err(ApiError::bad_request)?;
    if !loaded.documents.contains_key(&id) {
        return Err(ApiError::not_found(format!(
            "document `{id}` does not exist"
        )));
    }
    kataan_core::query::neighbors(&loaded, &id, query.predicate.as_deref(), query.direction)
        .map(Json)
        .map_err(ApiError::from)
}

pub async fn subgraph(
    State(state): State<AppState>,
    Query(query): Query<SubgraphQuery>,
) -> Result<Json<kataan_core::views::GraphView>, ApiError> {
    // Walks every node and every edge, then serializes the lot — unbounded CPU
    // is exactly what the pool is for, and the ceiling in core is what stops the
    // response body being unbounded too.
    blocking(move || {
        let loaded = read_loaded_vault(&state)?;
        // Through `core_error`, not a bare `?`: a limit the caller chose is the
        // caller's mistake, and the blanket conversion would report it as a 500.
        kataan_core::query::subgraph(
            &loaded,
            query.types.as_slice(),
            query.predicates.as_slice(),
            query.limit,
        )
        .map(|graph| graph.into_view(query.summary))
        .map_err(core_error)
    })
    .await
    .map(Json)
}

pub async fn document(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ThemeQuery>,
) -> Result<Json<DocumentResponse>, ApiError> {
    blocking(move || document_response(&state, &id, query.theme.as_deref()))
        .await
        .map(Json)
}

pub async fn ontology(
    State(state): State<AppState>,
    Query(query): Query<kataan_core::views::OntologyQuery>,
) -> Result<Json<kataan_core::views::OntologyView>, ApiError> {
    // Counts every document by type, so it scales with the vault.
    blocking(move || {
        let loaded = read_loaded_vault(&state)?;
        query.resolve(&loaded).map_err(core_error)
    })
    .await
    .map(Json)
}

pub async fn schema(
    State(state): State<AppState>,
    Path(kind): Path<String>,
) -> Result<Json<kataan_core::schema::TomlSchemaResponse>, ApiError> {
    let loaded = read_loaded_vault(&state).ok();
    let response = kataan_core::schema::schema_response(&kind, loaded.as_deref())
        .ok_or_else(|| ApiError::not_found(format!("unknown schema kind `{kind}`")))?;
    Ok(Json(response))
}

/// Refuse a state-changing request that a foreign page triggered.
///
/// Neither write route takes a body, so a plain `<form method="POST">` on any
/// site the user visits is a CORS "simple request": no preflight, no `Origin`
/// enforcement by the browser, and the side effect fires. Binding to localhost
/// does not help. Non-browser callers (curl, the CLI) send neither header and
/// are unaffected.
pub async fn validate(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<ValidateResponse>, ApiError> {
    reject_cross_site(&headers)?;
    debug!(vault = %state.vault_path.display(), "validating vault");
    // Read-only, but it finishes by publishing a fresh snapshot, and publishing
    // is sequenced with writing: an unlocked reload can swap in a vault older
    // than the one a concurrent write already published.
    blocking(move || {
        let _writer = state.lock_writes();
        let report =
            kataan_core::validate::validate(state.vault_path.as_ref()).map_err(core_error)?;
        let ok = report.is_ok();
        if let Ok(mut last) = state.last_validation_ok.write() { *last = Some(ok); }
        let diagnostics = report
            .diagnostics
            .iter()
            .map(DiagnosticResponse::from)
            .collect();

        match state.reload() {
            Ok(()) => {
                debug!(vault = %state.vault_path.display(), "reloaded vault after validation")
            }
            Err(error) => {
                debug!(vault = %state.vault_path.display(), error = %error, "vault reload after validation skipped")
            }
        }

        Ok(ValidateResponse { ok, diagnostics })
    })
    .await
    .map(Json)
}

pub async fn rebuild_indexes(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<OkResponse>, ApiError> {
    reject_cross_site(&headers)?;
    info!(vault = %state.vault_path.display(), "rebuilding indexes");
    // Rewrites every folder index in the vault, so it is a writer and takes the
    // writer lock: without it a concurrent `PATCH` could be acknowledged and
    // then overwritten by this rebuild's older reconstruction of the sidecar.
    blocking(move || {
        let _writer = state.lock_writes();
        state.freshness.changed();
        kataan_core::rebuild::rebuild_indexes(state.vault_path.as_ref()).map_err(core_error)?;
        state.reload().map_err(core_error)?;
        info!(vault = %state.vault_path.display(), "reloaded vault after rebuild");
        Ok(OkResponse { ok: true })
    })
    .await
    .map(Json)
}

/// An API failure carrying the HTTP status it should map to. Handlers build the
/// semantic variants (`not_found`, `bad_request`, `too_large`); any other error
/// converts via `From` and is treated as an internal 500.
mod error;
mod render;
mod support;
mod write;
use support::*;

#[cfg(test)]
mod tests;
