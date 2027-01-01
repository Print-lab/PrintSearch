//! Local web interface and JSON API. Listens on 127.0.0.1 unless PRINTSEARCH_BIND says otherwise (see net.rs).
use crate::access::{self, Denied, Identity};
use crate::admin;
use crate::commands::{self, Ctx};
use crate::config::{Account, Config, Role};
use crate::export;
use crate::import;
use crate::log::{self, log_info, log_warn};
use crate::net;
use crate::library;
use crate::profile::{Profile, Store};
use crate::providers::{provider, thingiverse, valid_id, Model, Site};
use crate::search::{search_all, Filters, PriceFilter, Sort};
use axum::{
    extract::{ConnectInfo, DefaultBodyLimit, Extension, Path, Query, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{net::{IpAddr, SocketAddr}, sync::Arc};
use tokio::sync::Mutex;

pub(crate) type Shared = Arc<Mutex<Config>>;
type ApiResult = Result<Json<Value>, (StatusCode, String)>;

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::BAD_GATEWAY, format!("{e:#}"))
}
fn site_of(k: &str) -> Result<Site, (StatusCode, String)> {
    Site::from_key(k).ok_or((StatusCode::BAD_REQUEST, format!("unknown site: {k}")))
}

/// Who is asking and from where, decided for every request by `authorize` and read by the handlers.
#[derive(Clone)]
pub(crate) struct Who {
    pub(crate) identity: Identity,
    /// The request comes from the computer running PrintSearch
    local: bool,
    ip: IpAddr,
}

fn cookie_token(h: &HeaderMap) -> Option<String> {
    h.get(header::COOKIE)?.to_str().ok().and_then(admin::token_from_cookies).map(String::from)
}

/// Protection against third-party web pages (CSRF, "DNS rebinding"): only requests addressed to one of our host names
/// and, when they carry an origin, coming from one of our host names are accepted. Then the request is tied to an
/// account (the session cookie) and checked against the access level of its route (see access.rs).
/// A web page elsewhere can make the browser send a GET without `Origin` (image, link, frame): it could start
/// searches or a Thingiverse login. Browsers say where a request comes from; programs send nothing.
fn foreign_request(path: &str, fetch_site: Option<&str>) -> bool {
    (path.starts_with("/api/") || path.starts_with("/auth/")) && !matches!(fetch_site, None | Some("same-origin" | "none"))
}

/// No page may frame the interface (clickjacking), and no address leaks to the sites it links to.
async fn secure_headers(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let mut res = next.run(req).await;
    for (name, value) in [("x-frame-options", "DENY"), ("content-security-policy", "frame-ancestors 'none'"),
        ("x-content-type-options", "nosniff"), ("referrer-policy", "no-referrer")] {
        res.headers_mut().insert(name, header::HeaderValue::from_static(value));
    }
    res
}

#[cfg(test)]
mod request_tests {
    #[test]
    fn other_sites_cannot_reach_the_api() {
        use super::foreign_request as f;
        assert!(f("/api/search", Some("cross-site")) && f("/auth/thingiverse", Some("same-site")));
        assert!(!f("/api/search", Some("same-origin")) && !f("/api/search", None));
        assert!(!f("/callback", Some("cross-site")) && !f("/", Some("cross-site")));
    }
}

async fn authorize(State(cfg): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, mut req: Request, next: Next) -> Response {
    let (accounts, guest_search, hosts, account) = {
        let c = cfg.lock().await;
        let token = cookie_token(req.headers());
        let account = admin::session_user(token.as_deref()).and_then(|u| c.account(&u).map(|a| (a.username.clone(), a.role)));
        (!c.accounts.is_empty(), c.network.guest_search, net::allowed_hosts(&c.network.extra_hosts), account)
    };
    let open_network = !net::is_loopback_only();
    let host_ok = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).is_some_and(|h| net::host_ok(h, &hosts, net::PORT, open_network));
    let origin_ok = match req.headers().get(header::ORIGIN).and_then(|o| o.to_str().ok()) {
        None => true,
        Some(o) => net::origin_ok(o, &hosts, net::PORT, open_network),
    };
    if !(host_ok && origin_ok) {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    }
    if foreign_request(req.uri().path(), req.headers().get("sec-fetch-site").and_then(|v| v.to_str().ok())) {
        return (StatusCode::FORBIDDEN, "request from another site refused").into_response();
    }
    let local = net::is_local_peer(peer.ip(), net::specific_bind_ip(), &net::trusted_local_peers());
    // Programs: an API key instead of a session, for the search and MCP only. `/mcp` accepts nothing else.
    let path = req.uri().path();
    let bearer = req.headers().get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer "));
    if path == "/mcp" || (path == "/api/search" && bearer.is_some()) {
        let identity = match bearer { Some(k) => crate::api::identify(&*cfg.lock().await, k), None => None };
        let Some(identity) = identity else {
            return (StatusCode::UNAUTHORIZED, "a valid PrintSearch API key is required").into_response();
        };
        req.extensions_mut().insert(Who { identity, local, ip: peer.ip() });
        return next.run(req).await;
    }
    let identity = match account {
        Some((username, role)) => Identity::Account { username, role },
        None if !accounts && local => Identity::Owner,
        None => Identity::Guest,
    };
    // Without any account, a network opened with PRINTSEARCH_BIND keeps its former behaviour: other computers may search.
    let guest_search = guest_search || (!accounts && net::bind_from_env() && open_network);
    let access = access::classify(req.method(), req.uri().path());
    if let Err(d) = access::decide(access, &identity, local, accounts, guest_search) {
        return match d {
            Denied::LoginRequired => (StatusCode::UNAUTHORIZED, "login required").into_response(),
            Denied::AdminRequired => (StatusCode::FORBIDDEN, "administrator rights required").into_response(),
            Denied::LocalOnly => {
                log_warn!("refused {} {} from {}: only available from the computer running PrintSearch", req.method(), req.uri().path(), peer.ip());
                (StatusCode::FORBIDDEN, "this action is only available from the computer running PrintSearch").into_response()
            }
        };
    }
    req.extensions_mut().insert(Who { identity, local, ip: peer.ip() });
    next.run(req).await
}

/// Serves until the application quits or the network setting changes (`rebind`): the caller then listens again.
pub async fn run(listener: std::net::TcpListener, open_browser: bool, mut rebind: tokio::sync::watch::Receiver<u64>) -> anyhow::Result<()> {
    let mut cfg = Config::load();
    // upgrade from a version without accounts: the old library, likes, history and connections go to the first administrator
    match Store::host().and_then(|host| crate::profile::adopt_legacy_data(&mut cfg, &host, Store::user)) {
        Ok(true) => match cfg.save() {
            Ok(()) => log_info!("data from before the accounts moved to the first administrator"),
            Err(e) => log_warn!("could not save the configuration after moving the old data: {e:#}"),
        },
        Ok(false) => {}
        Err(e) => log_warn!("could not move the data from before the accounts: {e:#}"),
    }
    crate::browser::set_choice(cfg.browser.clone());
    let state: Shared = Arc::new(Mutex::new(cfg));
    let app = Router::new()
        .route("/", get(index))
        .route("/icons/{name}", get(icon))
        .route("/api/search", get(search))
        .route("/api/apikey", get(crate::api::key_get).post(crate::api::key_post))
        .route("/mcp", post(crate::api::mcp))
        .route("/api/status", get(status))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/browser", get(browser_info).post(browser_set))
        .route("/api/update", get(update_info))
        .route("/api/like", post(like))
        .route("/api/collect", post(collect))
        .route("/api/library", get(library_get).post(library_post))
        .route("/api/library/export", get(library_export))
        .route("/api/profile", get(profile_get))
        .route("/api/history", post(history_set))
        .route("/api/admin/session", get(admin_session))
        .route("/api/admin/create", post(admin_create))
        .route("/api/admin/login", post(admin_login))
        .route("/api/admin/logout", post(admin_logout))
        .route("/api/admin/password", post(admin_password))
        .route("/api/admin/setup-done", post(setup_done))
        .route("/api/accounts", get(accounts_list).post(accounts_add))
        .route("/api/accounts/delete", post(accounts_delete))
        .route("/api/accounts/role", post(accounts_role))
        .route("/api/accounts/password", post(accounts_password))
        .route("/api/network", get(network_get).post(network_set))
        .route("/api/settings/export", post(settings_export))
        .route("/api/settings/import", post(settings_import).layer(DefaultBodyLimit::max(import::MAX_FILE_BYTES))) // a library file is larger than any other request
        .route("/api/command", post(command))
        .route("/api/logs", get(logs_text))
        .route("/api/logs/export", get(logs_export))
        .route("/api/quit", post(quit))
        .route("/api/lang", post(set_lang))
        .route("/auth/thingiverse", get(auth_thingiverse))
        .route("/callback", get(callback))
        .layer(DefaultBodyLimit::max(64 * 1024)) // no request from the interface needs more
        .layer(middleware::from_fn_with_state(state.clone(), authorize))
        .layer(axum::middleware::from_fn(secure_headers))
        .with_state(state);
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    log_info!("web interface ready on {}", crate::net::url());
    println!("Web interface: {} (Ctrl+C to stop)", crate::net::url());
    if open_browser {
        let _ = open::that(crate::net::url());
    }
    if !net::is_loopback_only() {
        log_warn!("listening beyond this computer: other computers need an account to use PrintSearch (plain HTTP, no encryption); administration stays on this computer");
        println!("Listening on the local network: other computers must sign in; administration stays on this computer (see the README).");
    }
    let stop = async move {
        tokio::select! {
            _ = crate::app::wait_quit() => {}
            _ = rebind.changed() => log_info!("listening address changed: restarting the listener"),
        }
    };
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(stop).await?;
    Ok(())
}

/// Where this person's files are (the computer's data folder for its owner, a folder of their own for an account).
pub(crate) fn store_of(who: &Who) -> Result<Store, (StatusCode, String)> {
    match &who.identity {
        Identity::Owner => Store::host().map_err(err),
        Identity::Account { username, .. } => Store::user(username).map_err(err),
        Identity::Guest => Err((StatusCode::UNAUTHORIZED, "login required".into())),
    }
}

/// The configuration as this person sees it: their own connections to the sites (the owner's are the computer's).
pub(crate) async fn view_of(cfg: &Shared, who: &Who) -> Result<Config, (StatusCode, String)> {
    let global = cfg.lock().await.clone();
    match &who.identity {
        Identity::Owner => Ok(global),
        Identity::Account { username, .. } => {
            let name = username.clone();
            let prof = blocking(move || Store::user(&name)?.load_profile()).await?;
            Ok(prof.config_view(&global))
        }
        Identity::Guest => Ok(Profile::default().config_view(&global)),
    }
}

#[derive(Deserialize)]
struct SearchParams {
    q: String,
    sites: Option<String>,
    limit: Option<usize>,
    page: Option<usize>,
    price: Option<PriceFilter>,
    sort: Option<Sort>,
    min_likes: Option<u64>,
    min_downloads: Option<u64>,
}

async fn search(State(cfg): State<Shared>, Extension(who): Extension<Who>, Query(p): Query<SearchParams>) -> ApiResult {
    let sites: Vec<Site> = match &p.sites {
        Some(s) if !s.is_empty() => s.split(',').filter_map(Site::from_key).collect(),
        _ => Site::ALL.to_vec(),
    };
    let filters = Filters {
        price: p.price.unwrap_or_default(),
        sort: p.sort.unwrap_or_default(),
        min_likes: p.min_likes.unwrap_or(0),
        min_downloads: p.min_downloads.unwrap_or(0),
    };
    let snapshot = view_of(&cfg, &who).await?;
    let out = search_all(&snapshot, &sites, &p.q, p.limit.unwrap_or(12).clamp(1, 100), p.page.unwrap_or(1).max(1), &filters).await;
    Ok(Json(json!({ "results": out.results, "errors": out.errors, "raw": out.raw, "skipped": out.skipped })))
}

async fn status(State(cfg): State<Shared>, Extension(who): Extension<Who>) -> ApiResult {
    let c = view_of(&cfg, &who).await?;
    let mut m: serde_json::Map<String, Value> = Site::ALL.iter().map(|s| (s.key().to_string(), json!(c.token_for(*s).is_some()))).collect();
    let oauth = std::env::var("THINGIVERSE_CLIENT_ID").is_ok() && std::env::var("THINGIVERSE_CLIENT_SECRET").is_ok();
    m.insert("thingiverse_oauth".into(), json!(oauth && who.local));
    m.insert("version".into(), json!(crate::update::current()));
    Ok(Json(Value::Object(m)))
}

#[derive(Deserialize)]
struct LoginBody {
    site: String,
    token: Option<String>,
}

async fn login(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<LoginBody>) -> ApiResult {
    let site = site_of(&b.site)?;
    if !site.supports_account() {
        return Err((StatusCode::BAD_REQUEST, format!("{} is searched without an account", site.key())));
    }
    let token = b.token.filter(|t| !t.trim().is_empty()).ok_or((StatusCode::BAD_REQUEST, "empty token".into()))?;
    if site == Site::Cults3d && crate::providers::cults::split_credentials(&token).is_none() {
        return Err((StatusCode::BAD_REQUEST, "for Cults, enter your username and your API key".into()));
    }
    let token = token.trim().to_string();
    save_token(&cfg, &who, site, Some(token)).await?;
    log_info!("token saved for {}", site.key());
    Ok(Json(json!({ "ok": true })))
}

/// Stores (or removes) a connection: in the computer's configuration for its owner, in the account's own profile otherwise.
async fn save_token(cfg: &Shared, who: &Who, site: Site, token: Option<String>) -> Result<(), (StatusCode, String)> {
    match &who.identity {
        Identity::Owner => {
            let mut c = cfg.lock().await;
            match token {
                Some(t) => c.tokens.insert(site.key().into(), t),
                None => c.tokens.remove(site.key()),
            };
            c.save().map_err(err)
        }
        Identity::Account { .. } => {
            let store = store_of(who)?;
            blocking(move || {
                store.update_profile(|p| {
                    match token {
                        Some(t) => p.tokens.insert(site.key().into(), t),
                        None => p.tokens.remove(site.key()),
                    };
                    Ok(())
                })
            })
            .await
        }
        Identity::Guest => Err((StatusCode::UNAUTHORIZED, "login required".into())),
    }
}

async fn logout(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<LoginBody>) -> ApiResult {
    let site = site_of(&b.site)?;
    save_token(&cfg, &who, site, None).await?;
    log_info!("token removed for {}", site.key());
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ActionBody {
    site: String,
    id: String,
    collection: Option<String>,
}

/// The token of the person's own connection (never another account's, never the operator's `THINGIVERSE_APP_TOKEN` for an
/// account: liking or filing under the operator's name would be wrong), and the view used to scrub error messages.
async fn token_of(cfg: &Shared, who: &Who, site: Site) -> Result<(String, Config), (StatusCode, String)> {
    let view = view_of(cfg, who).await?;
    let token = match &who.identity {
        Identity::Owner => view.token_for(site),
        _ => view.tokens.get(site.key()).cloned(),
    };
    token.map(|t| (t, view)).ok_or((StatusCode::UNAUTHORIZED, "not connected to this site: connect your account in the settings".into()))
}

async fn like(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<ActionBody>) -> ApiResult {
    let site = site_of(&b.site)?;
    if !site.can_like() {
        return Err((StatusCode::BAD_REQUEST, format!("Like is not available for {}", site.key())));
    }
    if !valid_id(&b.id) {
        return Err((StatusCode::BAD_REQUEST, "invalid model id".into()));
    }
    let (t, view) = token_of(&cfg, &who, site).await?;
    match provider(site).like(&b.id, &t).await {
        Ok(()) => log_info!("liked {} {}", site.key(), b.id),
        Err(e) => {
            let message = view.scrub(&format!("{e:#}"));
            log_warn!("like failed on {} {}: {message}", site.key(), b.id);
            return Err(err(message));
        }
    }
    // remembered for this person, so that the heart is still filled the next time
    let (store, key) = (store_of(&who)?, library::key_of(site, &b.id));
    if let Err(e) = blocking(move || store.update_profile(|p| {
        let _: () = p.add_like(&key);
        Ok(())
    })).await {
        log_warn!("like not remembered: {}", e.1);
    }
    Ok(Json(json!({ "ok": true })))
}

async fn collect(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<ActionBody>) -> ApiResult {
    let site = site_of(&b.site)?;
    if !site.can_collect() {
        return Err((StatusCode::BAD_REQUEST, format!("Collections are not available for {}", site.key())));
    }
    let (t, view) = token_of(&cfg, &who, site).await?;
    let col = b.collection.ok_or((StatusCode::BAD_REQUEST, "missing collection".into()))?;
    if !valid_id(&col) || !valid_id(&b.id) {
        return Err((StatusCode::BAD_REQUEST, "invalid id".into()));
    }
    match provider(site).add_to_collection(&col, &b.id, &t).await {
        Ok(()) => log_info!("added {} {} to collection {col}", site.key(), b.id),
        Err(e) => {
            let message = view.scrub(&format!("{e:#}"));
            log_warn!("add to collection failed on {} {}: {message}", site.key(), b.id);
            return Err(err(message));
        }
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------------------------------------
// Local library: favourites (★) and collections. Reserved to this computer (see net::remote_may).
// ---------------------------------------------------------------------------------------------

fn lib_err(e: anyhow::Error) -> (StatusCode, String) {
    match e.downcast_ref::<library::Invalid>() {
        Some(i) => (StatusCode::BAD_REQUEST, i.to_string()),
        None => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

/// The library is a small file read and written synchronously: done off the async threads so that a slow disk never stalls searches.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Result<T, (StatusCode, String)> {
    tokio::task::spawn_blocking(f).await.map_err(err)?.map_err(lib_err)
}

async fn library_get(Extension(who): Extension<Who>) -> ApiResult {
    let path = store_of(&who)?.library_path();
    Ok(Json(json!(blocking(move || library::load_at(&path)).await?)))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum LibraryAction {
    Favorite { model: Model, on: bool },
    CreateCollection { name: String, model: Option<Model> },
    RenameCollection { id: String, name: String },
    DeleteCollection { id: String },
    Collect { id: String, model: Model },
    Uncollect { id: String, key: String },
}

/// Applies one change and answers with the new lists of keys (the interface keeps the models it already has).
async fn library_post(Extension(who): Extension<Who>, Json(a): Json<LibraryAction>) -> ApiResult {
    let path = store_of(&who)?.library_path();
    let out = blocking(move || library::update_at(&path, |l| {
        match a {
            LibraryAction::Favorite { model, on } => {
                let key = library::key_of(model.site, &model.id);
                l.set_favorite(model, on)?;
                log_info!("library: {} {key}", if on { "starred" } else { "un-starred" });
            }
            LibraryAction::CreateCollection { name, model } => {
                let id = l.create_collection(&name)?;
                if let Some(m) = model {
                    l.add_to_collection(&id, m)?;
                }
                log_info!("library: collection {id} created");
            }
            LibraryAction::RenameCollection { id, name } => l.rename_collection(&id, &name)?,
            LibraryAction::DeleteCollection { id } => {
                l.delete_collection(&id)?;
                log_info!("library: collection {id} deleted");
            }
            LibraryAction::Collect { id, model } => l.add_to_collection(&id, model)?,
            LibraryAction::Uncollect { id, key } => l.remove_from_collection(&id, &key)?,
        }
        Ok(json!({ "favorites": l.favorites, "collections": l.collections }))
    }))
    .await?;
    Ok(Json(out))
}

async fn library_export(Extension(who): Extension<Who>) -> Result<Response, (StatusCode, String)> {
    let path = store_of(&who)?.library_path();
    let body = serde_json::to_string_pretty(&blocking(move || library::load_at(&path)).await?).map_err(err)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"printsearch-library-{}.json\"", log::stamp_for_filename())),
        ],
        body,
    )
        .into_response())
}

/// Search history and likes of the person.
async fn profile_get(Extension(who): Extension<Who>) -> ApiResult {
    let store = store_of(&who)?;
    let p = blocking(move || store.load_profile()).await?;
    Ok(Json(json!({ "history": p.history, "likes": p.likes })))
}

#[derive(Deserialize)]
struct HistoryBody {
    items: Vec<String>,
}

/// Replaces the person's search history by the list sent (cleaned and cut to 20).
async fn history_set(Extension(who): Extension<Who>, Json(b): Json<HistoryBody>) -> ApiResult {
    let store = store_of(&who)?;
    let items = b.items;
    let history = blocking(move || {
        store.update_profile(|p| {
            p.set_history(items);
            Ok(p.history.clone())
        })
    })
    .await?;
    Ok(Json(json!({ "history": history })))
}

// ---------------------------------------------------------------------------------------------
// First-start guide, accounts, network access (see admin.rs, access.rs).
// ---------------------------------------------------------------------------------------------

/// Hashing a password takes a moment on purpose: not on the async threads.
async fn off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, (StatusCode, String)> {
    tokio::task::spawn_blocking(f).await.map_err(err)
}

fn with_session(token: &str, body: Value) -> Response {
    ([(header::SET_COOKIE, admin::set_cookie(token))], Json(body)).into_response()
}

fn login_failure(e: admin::LoginError) -> (StatusCode, String) {
    match e {
        admin::LoginError::Locked(s) => (StatusCode::TOO_MANY_REQUESTS, format!("too many attempts: try again in {s} seconds")),
        admin::LoginError::Bad => (StatusCode::UNAUTHORIZED, "invalid user name or password".into()),
    }
}

/// Who the visitor is and what the interface may show them.
async fn admin_session(State(cfg): State<Shared>, Extension(who): Extension<Who>) -> Json<Value> {
    let c = cfg.lock().await;
    let accounts = !c.accounts.is_empty();
    let guest_search = c.network.guest_search || (!accounts && net::bind_from_env() && !net::is_loopback_only());
    let guest_ok = access::decide(access::Access::Search, &Identity::Guest, who.local, accounts, guest_search).is_ok();
    let (user, role) = match &who.identity {
        Identity::Account { username, role } => (Some(username.clone()), Some(role.key())),
        _ => (None, None),
    };
    Json(json!({
        "setup_done": c.setup_done,
        "accounts": c.accounts.len(),
        "admins": c.admin_count(),
        "user": user,
        "role": role,
        "owner": who.identity == Identity::Owner,
        "local": who.local,
        "guest_ok": guest_ok,
    }))
}

#[derive(Deserialize)]
struct Credentials {
    username: String,
    password: String,
}

/// Creates the administrator account (only when there is none) and signs in.
/// Creates an administrator account (only when there is none) and signs in. The first account of the computer takes over
/// what its owner had before accounts existed: library, likes, history, connections to the sites.
async fn admin_create(State(cfg): State<Shared>, Json(b): Json<Credentials>) -> Result<Response, (StatusCode, String)> {
    let busy = || (StatusCode::CONFLICT, "an administrator account already exists".to_string());
    if cfg.lock().await.admin_count() > 0 {
        return Err(busy());
    }
    let username = b.username.trim().to_string();
    let account = off_thread(move || admin::new_account(&username, &b.password, Role::Admin)).await?.map_err(|m| (StatusCode::BAD_REQUEST, m))?;
    let token = admin::new_session(&account.username).map_err(err)?;
    {
        let mut c = cfg.lock().await;
        if c.admin_count() > 0 {
            return Err(busy());
        }
        if c.account(&account.username).is_some() {
            return Err((StatusCode::CONFLICT, "this user name is already taken".into()));
        }
        if c.accounts.is_empty() {
            Store::user(&account.username).and_then(|st| st.adopt(&Store::host()?, c.tokens.clone())).map_err(err)?;
            c.tokens.clear();
        }
        c.accounts.push(account);
        c.setup_done = true;
        c.save().map_err(err)?;
    }
    log_info!("administrator account created");
    Ok(with_session(&token, json!({ "ok": true })))
}

async fn admin_login(State(cfg): State<Shared>, Extension(who): Extension<Who>, headers: HeaderMap, Json(b): Json<Credentials>) -> Result<Response, (StatusCode, String)> {
    let (account, none_yet) = {
        let c = cfg.lock().await;
        (c.account(&b.username).cloned(), c.accounts.is_empty())
    };
    if none_yet {
        return Err((StatusCode::BAD_REQUEST, "there is no account yet".into()));
    }
    let (name, ip) = (b.username.clone(), who.ip);
    let acc = account.clone();
    let verdict = off_thread(move || admin::verify_account(acc.as_ref(), &name, &b.password, Some(ip))).await?;
    match (verdict, account) {
        (Ok(()), Some(a)) => {
            if let Some(old) = cookie_token(&headers) {
                admin::end_session(&old); // signing in again replaces the session this browser had
            }
            let token = admin::new_session(&a.username).map_err(err)?;
            log_info!("{} signed in", a.username);
            Ok(with_session(&token, json!({ "ok": true })))
        }
        (Err(e), _) => {
            log_warn!("sign-in refused from {}", who.ip);
            Err(login_failure(e))
        }
        (Ok(()), None) => Err(login_failure(admin::LoginError::Bad)),
    }
}

async fn admin_logout(headers: HeaderMap) -> Response {
    if let Some(t) = cookie_token(&headers) {
        admin::end_session(&t);
    }
    ([(header::SET_COOKIE, admin::clear_cookie())], Json(json!({ "ok": true }))).into_response()
}

#[derive(Deserialize)]
struct PasswordChange {
    current: String,
    new: String,
}

/// Needs a session (see admin::needs_admin) and the current password. Closes the other sessions.
/// Changes the password of the signed-in account (needs the current one). Closes its other sessions.
async fn admin_password(State(cfg): State<Shared>, Extension(who): Extension<Who>, headers: HeaderMap, Json(b): Json<PasswordChange>) -> ApiResult {
    let Identity::Account { username, .. } = &who.identity else {
        return Err((StatusCode::BAD_REQUEST, "there is no account".into()));
    };
    let account = cfg.lock().await.account(username).cloned().ok_or((StatusCode::UNAUTHORIZED, "login required".to_string()))?;
    let (current, new, user, ip) = (b.current, b.new, account.username.clone(), who.ip);
    let acc = account.clone();
    off_thread(move || admin::verify_account(Some(&acc), &acc.username, &current, Some(ip))).await?.map_err(login_failure)?;
    let role = account.role;
    let updated = off_thread(move || admin::new_account(&user, &new, role)).await?.map_err(|m| (StatusCode::BAD_REQUEST, m))?;
    {
        let mut c = cfg.lock().await;
        let a = c.accounts.iter_mut().find(|a| a.username.eq_ignore_ascii_case(&account.username)).ok_or((StatusCode::UNAUTHORIZED, "login required".to_string()))?;
        a.hash = updated.hash;
        c.save().map_err(err)?;
    }
    if let Some(t) = cookie_token(&headers) {
        admin::end_other_sessions(&account.username, &t);
    }
    log_info!("{} changed their password", account.username);
    Ok(Json(json!({ "ok": true })))
}

/// The first-start guide was finished or skipped.
async fn setup_done(State(cfg): State<Shared>) -> ApiResult {
    let mut c = cfg.lock().await;
    if !c.setup_done {
        c.setup_done = true;
        c.save().map_err(err)?;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ExportBody {
    #[serde(default)]
    secrets: bool,
    #[serde(default)]
    library: bool,
    /// Needed to include the tokens when an administrator account exists
    password: Option<String>,
}

async fn settings_export(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<ExportBody>) -> ApiResult {
    let global = cfg.lock().await.clone();
    let store = store_of(&who)?;
    let (own_tokens, person) = match &who.identity {
        Identity::Account { username, .. } => {
            let st = store.clone();
            (blocking(move || st.load_profile()).await?.tokens, Some(username.clone()))
        }
        _ => (global.tokens.clone(), None),
    };
    if b.secrets {
        if let Identity::Account { username, .. } = &who.identity {
            let (acc, name, pw, ip) = (global.account(username).cloned(), username.clone(), b.password.unwrap_or_default(), who.ip);
            off_thread(move || admin::verify_account(acc.as_ref(), &name, &pw, Some(ip))).await?.map_err(login_failure)?;
        }
    }
    let lib = if b.library {
        let path = store.library_path();
        Some(blocking(move || library::load_at(&path)).await?)
    } else {
        None
    };
    log_info!("settings exported (tokens: {}, library: {})", b.secrets, b.library);
    Ok(Json(export::build(&global, &own_tokens, person.as_deref(), who.identity.is_admin(), b.secrets, lib.as_ref())))
}

#[derive(Deserialize)]
struct ImportBody {
    /// The settings file, as written by the export
    file: Value,
    /// Only check the file and say what would be imported
    #[serde(default)]
    dry_run: bool,
    #[serde(default = "yes")]
    tokens: bool,
    #[serde(default = "yes")]
    library: bool,
}

fn yes() -> bool {
    true
}

/// Restores what an export holds, for the person asking and nobody else: their connections, then their library (added to,
/// never replaced). With `dry_run` nothing is written. The application-wide settings are never imported (see import.rs).
async fn settings_import(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<ImportBody>) -> ApiResult {
    let plan = import::parse(&b.file, b.tokens, b.library).map_err(|m| (StatusCode::BAD_REQUEST, m))?;
    let path = store_of(&who)?.library_path();
    let report = match plan.library.clone() {
        Some(file) => {
            let dry = b.dry_run;
            Some(
                blocking(move || if dry { library::load_at(&path)?.merge_json(&file) } else { library::update_at(&path, |l| l.merge_json(&file)) })
                    .await?,
            )
        }
        None => None,
    };
    if !b.dry_run {
        for (site, token) in &plan.tokens {
            save_token(&cfg, &who, *site, Some(token.clone())).await?;
        }
        log_info!("settings imported (connections: {}, library: {})", plan.tokens.len(), report.is_some());
    }
    Ok(Json(import::summary(&plan, report.as_ref(), !b.dry_run)))
}

// ---- Accounts (administrators, from this computer)

fn account_json(a: &Account) -> Value {
    json!({ "username": a.username, "role": a.role.key(), "created": a.created })
}

async fn accounts_list(State(cfg): State<Shared>) -> ApiResult {
    let c = cfg.lock().await;
    Ok(Json(json!({ "accounts": c.accounts.iter().map(account_json).collect::<Vec<_>>() })))
}

#[derive(Deserialize)]
struct NewAccount {
    username: String,
    password: String,
    role: Role,
}

async fn accounts_add(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<NewAccount>) -> ApiResult {
    if who.identity == Identity::Owner {
        return Err((StatusCode::BAD_REQUEST, "create the administrator account first".into()));
    }
    let username = b.username.trim().to_string();
    if cfg.lock().await.account(&username).is_some() {
        return Err((StatusCode::CONFLICT, "a user with this name already exists".into()));
    }
    let role = b.role;
    let account = off_thread(move || admin::new_account(&username, &b.password, role)).await?.map_err(|m| (StatusCode::BAD_REQUEST, m))?;
    let out = account_json(&account);
    {
        let mut c = cfg.lock().await;
        if c.account(&account.username).is_some() {
            return Err((StatusCode::CONFLICT, "a user with this name already exists".into()));
        }
        // (an account deleted with "keep the data" gets that data back if a new account takes the same name)
        Store::user(&account.username).map_err(err)?;
        c.accounts.push(account);
        c.save().map_err(err)?;
    }
    log_info!("account created ({})", b.role.key());
    Ok(Json(out))
}

#[derive(Deserialize)]
struct AccountRef {
    username: String,
    #[serde(default)]
    delete_data: bool,
}

async fn accounts_delete(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<AccountRef>) -> ApiResult {
    let name = {
        let mut c = cfg.lock().await;
        let target = c.account(&b.username).cloned().ok_or((StatusCode::BAD_REQUEST, "unknown account".to_string()))?;
        if who.identity.username().is_some_and(|u| u.eq_ignore_ascii_case(&target.username)) {
            return Err((StatusCode::BAD_REQUEST, "you cannot delete the account you are using".into()));
        }
        if target.role == Role::Admin && c.admin_count() <= 1 {
            return Err((StatusCode::BAD_REQUEST, "this is the last administrator".into()));
        }
        c.accounts.retain(|a| !a.username.eq_ignore_ascii_case(&target.username));
        c.save().map_err(err)?;
        target.username
    };
    admin::end_user_sessions(&name);
    if b.delete_data {
        let n = name.clone();
        blocking(move || Store::delete_user_data(&n)).await?;
    }
    log_info!("account deleted (data deleted: {})", b.delete_data);
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct RoleBody {
    username: String,
    role: Role,
}

async fn accounts_role(State(cfg): State<Shared>, Json(b): Json<RoleBody>) -> ApiResult {
    let mut c = cfg.lock().await;
    let target = c.account(&b.username).cloned().ok_or((StatusCode::BAD_REQUEST, "unknown account".to_string()))?;
    if target.role == Role::Admin && b.role == Role::User && c.admin_count() <= 1 {
        return Err((StatusCode::BAD_REQUEST, "this is the last administrator".into()));
    }
    if let Some(a) = c.accounts.iter_mut().find(|a| a.username.eq_ignore_ascii_case(&target.username)) {
        a.role = b.role;
    }
    c.save().map_err(err)?;
    log_info!("an account is now {}", b.role.key());
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ResetBody {
    username: String,
    password: String,
}

/// An administrator sets a new password for another account (the person signs in again).
async fn accounts_password(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<ResetBody>) -> ApiResult {
    let target = cfg.lock().await.account(&b.username).cloned().ok_or((StatusCode::BAD_REQUEST, "unknown account".to_string()))?;
    if who.identity.username().is_some_and(|u| u.eq_ignore_ascii_case(&target.username)) {
        return Err((StatusCode::BAD_REQUEST, "to change your own password, use \"Change the password\"".into()));
    }
    let (name, role, pw) = (target.username.clone(), target.role, b.password);
    let updated = off_thread(move || admin::new_account(&name, &pw, role)).await?.map_err(|m| (StatusCode::BAD_REQUEST, m))?;
    {
        let mut c = cfg.lock().await;
        if let Some(a) = c.accounts.iter_mut().find(|a| a.username.eq_ignore_ascii_case(&target.username)) {
            a.hash = updated.hash;
        }
        c.save().map_err(err)?;
    }
    admin::end_user_sessions(&target.username);
    log_info!("password of an account reset by an administrator");
    Ok(Json(json!({ "ok": true })))
}

// ---- Network access (administrators, from this computer)

async fn network_json(cfg: &Shared) -> Value {
    let c = cfg.lock().await;
    let n = &c.network;
    let listening = !net::is_loopback_only();
    let mut urls: Vec<String> = Vec::new();
    if listening {
        if let Some(ip) = net::primary_lan_ip() {
            urls.push(format!("http://{ip}:{}", net::PORT));
        }
        urls.extend(n.extra_hosts.iter().map(|h| format!("http://{h}:{}", net::PORT)));
    }
    json!({
        "lan": n.lan, "guest_search": n.guest_search, "extra_hosts": n.extra_hosts,
        "listening": listening, "env_override": net::bind_from_env(), "urls": urls,
        "has_admin": c.admin_count() > 0, "port": net::PORT,
    })
}

async fn network_get(State(cfg): State<Shared>) -> ApiResult {
    Ok(Json(network_json(&cfg).await))
}

#[derive(Deserialize)]
struct NetworkBody {
    lan: bool,
    guest_search: bool,
    #[serde(default)]
    extra_hosts: Vec<String>,
}

/// Saves the network settings. Turning network access on or off makes the server listen again, right after this answer.
async fn network_set(State(cfg): State<Shared>, Json(b): Json<NetworkBody>) -> ApiResult {
    let hosts = net::clean_extra_hosts(&b.extra_hosts).map_err(|m| (StatusCode::BAD_REQUEST, m))?;
    let changed_lan = {
        let mut c = cfg.lock().await;
        if b.lan && c.admin_count() == 0 {
            return Err((StatusCode::BAD_REQUEST, "create an administrator account before opening the network".into()));
        }
        let changed = c.network.lan != b.lan;
        c.network = crate::config::Network { lan: b.lan, guest_search: b.guest_search, extra_hosts: hosts };
        c.save().map_err(err)?;
        changed
    };
    net::set_lan(b.lan);
    let restarting = changed_lan && !net::bind_from_env();
    if restarting {
        log_info!("network access {}", if b.lan { "turned on" } else { "turned off" });
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await; // after this answer has been sent
            crate::app::request_rebind();
        });
    }
    let mut out = network_json(&cfg).await;
    out["restarting"] = json!(restarting);
    Ok(Json(out))
}

/// Moment an OAuth login was started from the interface: a third-party page cannot
/// slip its own authorization code into /callback unless the user has clicked "Connect".
static OAUTH_PENDING: std::sync::Mutex<Option<(std::time::Instant, Option<String>)>> = std::sync::Mutex::new(None);

async fn auth_thingiverse(Extension(who): Extension<Who>) -> Result<Redirect, (StatusCode, String)> {
    let url = thingiverse::authorize_url().map_err(err)?;
    *OAUTH_PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), who.identity.username().map(String::from)));
    Ok(Redirect::to(&url))
}

#[derive(Deserialize)]
struct CallbackParams {
    code: String,
}

async fn callback(State(cfg): State<Shared>, Query(p): Query<CallbackParams>) -> Result<Redirect, (StatusCode, String)> {
    let pending = OAUTH_PENDING.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some((started, user)) = pending.filter(|(t, _)| t.elapsed() < std::time::Duration::from_secs(600)) else {
        log_warn!("OAuth callback refused: no login in progress");
        return Err((StatusCode::FORBIDDEN, "no Thingiverse login in progress".into()));
    };
    let _ = started;
    let token = thingiverse::exchange_code(&p.code).await.map_err(|e| {
        log_warn!("Thingiverse OAuth failed: {e:#}");
        err(e)
    })?;
    log_info!("Thingiverse connected through OAuth");
    match user {
        // the token goes to the account that started the login, not to whoever is signed in when the browser comes back
        Some(name) => {
            blocking(move || Store::user(&name)?.update_profile(|p| {
                let _: () = drop(p.tokens.insert("thingiverse".into(), token));
                Ok(())
            })).await?;
        }
        None => {
            let mut c = cfg.lock().await;
            c.tokens.insert("thingiverse".into(), token);
            c.save().map_err(err)?;
        }
    }
    Ok(Redirect::to("/#parametres"))
}

/// Site icons, built into the binary (replaceable: see web/icons/).
const PAGE: &str = include_str!("../web/index.html");

/// Fingerprint of the page: a browser that already has it is told "unchanged" instead of receiving about 130 KB again.
static PAGE_ETAG: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let hash = PAGE.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("\"{hash:016x}\"")
});

/// Does an `If-None-Match` header (a list of tags, possibly weak, or `*`) match this tag?
fn etag_fresh(if_none_match: &str, etag: &str) -> bool {
    if_none_match.split(',').map(|t| t.trim().trim_start_matches("W/")).any(|t| t == etag || t == "*")
}

/// The page contains nothing about anybody (everything personal is fetched after the sign-in), so it is the same for all.
async fn index(headers: HeaderMap) -> Response {
    let etag = PAGE_ETAG.as_str();
    let tags = [(header::ETAG, etag.to_string()), (header::CACHE_CONTROL, "no-cache".to_string())];
    if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| etag_fresh(v, etag)) {
        return (StatusCode::NOT_MODIFIED, tags).into_response();
    }
    (tags, Html(PAGE)).into_response()
}

async fn icon(Path(name): Path<String>) -> Result<([(header::HeaderName, &'static str); 2], &'static str), StatusCode> {
    let svg = match name.as_str() {
        "thingiverse.svg" => include_str!("../web/icons/thingiverse.svg"),
        "printables.svg" => include_str!("../web/icons/printables.svg"),
        "makerworld.svg" => include_str!("../web/icons/makerworld.svg"),
        "thangs.svg" => include_str!("../web/icons/thangs.svg"),
        "cults3d.svg" => include_str!("../web/icons/cults3d.svg"),
        "myminifactory.svg" => include_str!("../web/icons/myminifactory.svg"),
        "atomm.svg" => include_str!("../web/icons/atomm.svg"),
        _ => return Err(StatusCode::NOT_FOUND),
    };
    Ok(([(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "public, max-age=86400")], svg))
}

fn browser_json(choice: Option<String>) -> Value {
    json!({
        "choice": choice.clone().unwrap_or_else(|| "auto".into()),
        "detected": crate::browser::detect(),
        "effective": crate::browser::effective(choice.as_deref()),
    })
}

async fn browser_info(State(cfg): State<Shared>) -> Json<Value> {
    let choice = cfg.lock().await.browser.clone();
    Json(browser_json(choice))
}

#[derive(Deserialize)]
struct BrowserBody {
    choice: String,
}

async fn browser_set(State(cfg): State<Shared>, Json(b): Json<BrowserBody>) -> ApiResult {
    let choice = b.choice.trim().to_string();
    crate::browser::validate_choice(&choice).map_err(|e| (StatusCode::BAD_REQUEST, format!("{e:#}")))?;
    let stored = if choice.is_empty() || choice == "auto" { None } else { Some(choice) };
    {
        let mut c = cfg.lock().await;
        c.browser = stored.clone();
        c.save().map_err(err)?;
    }
    log_info!("search browser set to {}", stored.as_deref().unwrap_or("auto"));
    crate::browser::set_choice(stored.clone());
    Ok(Json(browser_json(stored)))
}

#[derive(Deserialize)]
struct UpdateParams {
    force: Option<u8>,
}

async fn update_info(Query(p): Query<UpdateParams>) -> ApiResult {
    let info = crate::update::check(p.force == Some(1)).await.map_err(err)?;
    Ok(Json(json!(info)))
}

// ---------------------------------------------------------------------------------------------
// Console, log, shutdown, language
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct CommandBody {
    line: String,
}

async fn command(State(cfg): State<Shared>, Json(b): Json<CommandBody>) -> ApiResult {
    if b.line.len() > 2000 {
        return Err((StatusCode::BAD_REQUEST, "command too long".into()));
    }
    let output = commands::run_line(&Ctx { cfg, in_app: true }, &b.line).await;
    Ok(Json(json!({ "output": output })))
}

#[derive(Deserialize)]
struct LogParams {
    n: Option<usize>,
    level: Option<log::Level>,
}

async fn logs_text(Query(p): Query<LogParams>) -> impl IntoResponse {
    let lines = log::tail(p.n.unwrap_or(200).min(5000), p.level.unwrap_or(log::Level::Info));
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], lines.join("\n"))
}

async fn logs_export(State(cfg): State<Shared>) -> impl IntoResponse {
    let body = log::export_text(&commands::system_info(&Ctx { cfg, in_app: true }).await);
    (
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"printsearch-logs-{}.txt\"", log::stamp_for_filename())),
        ],
        body,
    )
}

async fn quit() -> Json<Value> {
    crate::app::request_quit();
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct LangBody {
    lang: String,
}

/// Remembers the interface language (for the tray icon menu at the next start).
/// The language of the tray icon menu: a setting of the computer, changed by administrators only (the interface language
/// of each person is kept by their browser).
async fn set_lang(State(cfg): State<Shared>, Extension(who): Extension<Who>, Json(b): Json<LangBody>) -> ApiResult {
    if !["en", "fr", "de"].contains(&b.lang.as_str()) {
        return Err((StatusCode::BAD_REQUEST, "unsupported language".into()));
    }
    if who.identity.is_admin() {
        let mut c = cfg.lock().await;
        if c.lang.as_deref() != Some(b.lang.as_str()) {
            c.lang = Some(b.lang);
            c.save().map_err(err)?;
        }
    }
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etag_matching() {
        let tag = "\"abc\"";
        assert!(etag_fresh("\"abc\"", tag) && etag_fresh("W/\"abc\"", tag) && etag_fresh("\"x\", \"abc\"", tag) && etag_fresh("*", tag));
        assert!(!etag_fresh("\"abd\"", tag) && !etag_fresh("", tag) && !etag_fresh("abc", tag));
    }

    #[test]
    fn page_tag_is_stable_and_quoted() {
        let t = PAGE_ETAG.as_str();
        assert!(t.starts_with('"') && t.ends_with('"') && t.len() == 18, "{t}");
        assert_eq!(t, PAGE_ETAG.as_str());
    }
}
