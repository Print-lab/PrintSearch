//! Application commands. The same commands are used:
//!  - in a terminal: `printsearch search "vase" --price free`
//!  - in the console built into the web interface ("Console" page).
use crate::config::{Config, Role};
use crate::profile::Store;
use crate::log::{self, log_info, Level};
use crate::library::{self, Library};
use crate::providers::{provider, valid_id, Model, Site};
use crate::search::{search_all, Filters, PriceFilter, Sort};
use crate::{browser, update};
use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::{fmt::Write as _, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::Mutex;

#[derive(Parser)]
#[command(name = "printsearch", version, about = "Unified search for 3D models: Thingiverse, Printables, MakerWorld, Thangs, Cults and MyMiniFactory")]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Option<Cmd>,
}

#[derive(Subcommand)]
pub enum Cmd {
    /// Search one or several sites
    Search {
        query: String,
        #[arg(short, long, value_enum, num_args = 1.., value_delimiter = ',')]
        sites: Vec<Site>,
        /// Laser cutting / engraving files (MakerWorld "Laser & Cut", Atomm, Cults) instead of 3D models
        #[arg(long)]
        laser: bool,
        /// Results requested per site and per page
        #[arg(short, long, default_value_t = 10)]
        limit: usize,
        /// Results page (starts at 1)
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(long, value_enum, default_value_t = PriceFilter::All)]
        price: PriceFilter,
        #[arg(long, value_enum, default_value_t = Sort::Relevance)]
        sort: Sort,
        #[arg(long, default_value_t = 0)]
        min_likes: u64,
        #[arg(long, default_value_t = 0)]
        min_downloads: u64,
    },
    /// Connect to a site (Thingiverse: OAuth or --token; others: --token copied from the browser)
    Login {
        #[arg(value_enum)]
        site: Site,
        #[arg(long)]
        token: Option<String>,
    },
    /// Start the application (default command). Launched from a terminal, it detaches and runs in the background with a tray icon
    Serve {
        /// Open the web interface in your browser
        #[arg(long)]
        open: bool,
        /// Do not show the tray icon (keeps running in this terminal; Ctrl+C to stop)
        #[arg(long)]
        no_tray: bool,
        /// Stay attached to this terminal instead of detaching into the background (Ctrl+C to stop)
        #[arg(long)]
        foreground: bool,
    },
    /// Check GitHub for a newer version
    Update,
    /// List compatible browsers, or choose one: `browser auto|chrome|edge|brave|vivaldi|chromium|<path>`
    Browser { choice: Option<String> },
    /// Like a model on its site (your local favourites, the ★ of the web interface: `favorites`)
    Like {
        #[arg(value_enum)]
        site: Site,
        id: String,
    },
    /// Add a model to one of your online Thingiverse collections (your local collections: `collections`)
    Collect {
        #[arg(value_enum)]
        site: Site,
        collection: String,
        id: String,
    },
    /// Show the application log, or export / clear it: `logs`, `logs -n 200 --level warn`, `logs export [path]`, `logs path`, `logs clear`
    Logs {
        #[command(subcommand)]
        action: Option<LogsAction>,
        /// Number of lines to show
        #[arg(short = 'n', long, default_value_t = 50)]
        lines: usize,
        /// Minimum level to show
        #[arg(long, value_enum, default_value_t = Level::Info)]
        level: Level,
    },
    /// List your local favourites (the ★ in the web interface), or remove one: `favorites`, `favorites remove <site> <id>`
    Favorites {
        /// Whose favourites (needed when there are several accounts: see `admin status`)
        #[arg(long, global = true)]
        user: Option<String>,
        #[command(subcommand)]
        action: Option<FavAction>,
    },
    /// Manage your local collections: `collections`, `collections show <name>`, `new`, `rename`, `delete`, `remove`, `export`
    Collections {
        /// Whose collections (needed when there are several accounts: see `admin status`)
        #[arg(long, global = true)]
        user: Option<String>,
        #[command(subcommand)]
        action: Option<ColAction>,
    },
    /// Accounts: `admin status` (who exists), `admin reset` (lost administrator password: stop PrintSearch first)
    Admin {
        #[command(subcommand)]
        action: AdminAction,
    },
    /// Settings: `settings export [path] [--secrets] [--library]`, `settings import <file> [--dry-run]`
    Settings {
        #[command(subcommand)]
        action: SettingsAction,
    },
    /// Show the version, browser, connections and log location
    Status,
    /// MCP server on standard input/output, for AI applications (needs PRINTSEARCH_API_KEY and a running PrintSearch)
    Mcp,
    /// Close the running PrintSearch
    Quit,
}

#[derive(Subcommand)]
pub enum AdminAction {
    /// List the accounts and the network setting
    Status,
    /// Remove every administrator account (normal accounts and everybody's data are kept; create a new administrator in the web interface). PrintSearch must be stopped.
    Reset,
}

#[derive(Subcommand)]
pub enum SettingsAction {
    /// Write the settings to a JSON file (default: your Downloads folder). The connection tokens and the library are left out unless asked for.
    Export {
        path: Option<String>,
        /// Include the connection tokens (secret: keep the file private)
        #[arg(long)]
        secrets: bool,
        /// Include the favourites and collections
        #[arg(long)]
        library: bool,
        /// Whose connections and library (needed when there are several accounts)
        #[arg(long)]
        user: Option<String>,
    },
    /// Restore a file written by `settings export`: its connection tokens are saved and its favourites and collections are
    /// added to yours (nothing is deleted). Network access, accounts and the search browser are never imported.
    Import {
        path: String,
        /// Only show what the file would change
        #[arg(long)]
        dry_run: bool,
        /// Do not import the connection tokens
        #[arg(long)]
        no_tokens: bool,
        /// Do not import the favourites and collections
        #[arg(long)]
        no_library: bool,
        /// Whose connections and library (needed when there are several accounts)
        #[arg(long)]
        user: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum FavAction {
    /// Remove a model from the favourites
    Remove {
        #[arg(value_enum)]
        site: Site,
        id: String,
    },
}

#[derive(Subcommand)]
pub enum ColAction {
    /// List the models of a collection (name or identifier)
    Show { name: String },
    /// Create an empty collection (models are added from the web interface, with the 📁 button)
    New { name: String },
    /// Rename a collection
    Rename { name: String, new_name: String },
    /// Delete a collection (the models stay in the favourites if they are starred)
    Delete { name: String },
    /// Remove a model from a collection
    Remove {
        name: String,
        #[arg(value_enum)]
        site: Site,
        id: String,
    },
    /// Write the whole library (favourites and collections) to a JSON file (default: your Downloads folder)
    Export { path: Option<String> },
}

#[derive(Subcommand)]
pub enum LogsAction {
    /// Write the whole log, with a diagnostic header, to a file (default: your Downloads folder)
    Export { path: Option<String> },
    /// Print the location of the log file
    Path,
    /// Delete the log
    Clear,
}

/// Execution context: the shared configuration and where it runs.
#[derive(Clone)]
pub struct Ctx {
    pub cfg: Arc<Mutex<Config>>,
    /// true = executed inside the running application (built-in console); false = terminal
    pub in_app: bool,
}

fn price_text(p: Option<f64>) -> String {
    match p {
        Some(p) if p > 0.0 => format!("{p}"),
        Some(_) => "free".into(),
        None => "?".into(),
    }
}

/// Writes a file; when it holds secrets, only its owner may read it (on Linux and macOS).
fn write_private(path: &std::path::Path, body: &str, private: bool) -> std::io::Result<()> {
    std::fs::write(path, body)?;
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    let _ = private;
    Ok(())
}

/// Whose files a command works on: the account named by `--user`; the only account when there is just one; the computer's
/// owner when there are no accounts yet.
fn store_for(cfg: &Config, user: Option<&str>) -> Result<Store> {
    match user {
        Some(u) => Store::user(&cfg.account(u).with_context(|| format!("no account named {u:?} (see `admin status`)"))?.username),
        None => match cfg.accounts.as_slice() {
            [] => Store::host(),
            [only] => Store::user(&only.username),
            _ => bail!("several accounts exist: add --user <name> (see `admin status`)"),
        },
    }
}

fn model_line(m: &Model) -> String {
    format!("[{:<11}] {}  - {}\n              {}  (id: {})", m.site.key(), m.title, m.author, m.url, m.id)
}

fn show_models(out: &mut String, lib: &Library, keys: &[String]) -> Result<()> {
    for m in keys.iter().filter_map(|k| lib.models.get(k)) {
        writeln!(out, "{}", model_line(m))?;
    }
    Ok(())
}

pub async fn execute(cmd: Cmd, ctx: &Ctx, out: &mut String) -> Result<()> {
    match cmd {
        Cmd::Search { query, sites, laser, limit, page, price, sort, min_likes, min_downloads } => {
            let sites = match (sites.is_empty(), laser) {
                (false, _) => sites,
                (true, true) => Site::LASER.to_vec(),
                (true, false) => Site::ALL.to_vec(),
            };
            let filters = Filters { price, sort, min_likes, min_downloads };
            let snapshot = ctx.cfg.lock().await.clone();
            let res = search_all(&snapshot, &sites, &query, limit, page.max(1), &filters).await;
            for s in &res.skipped {
                writeln!(out, "[{}] skipped: needs an API key (`login {} --token ...`, see the README)", s.key(), s.credentials().key())?;
            }
            for (s, e) in &res.errors {
                writeln!(out, "[{s}] error: {e}")?;
            }
            for m in &res.results {
                writeln!(
                    out,
                    "[{:<11}] {} - {}  ♥{} ⬇{}  price: {}\n              {}  (id: {})",
                    m.site.key(),
                    m.title,
                    m.author,
                    m.likes.map_or("?".into(), |x| x.to_string()),
                    m.downloads.map_or("?".into(), |x| x.to_string()),
                    price_text(m.price),
                    m.url,
                    m.id
                )?;
            }
            writeln!(out, "{} result(s)", res.results.len())?;
        }
        Cmd::Login { site, token } => {
            if !site.supports_account() {
                bail!("{} is searched without an account: there is nothing to connect", site.key());
            }
            let t = match (site, token) {
                (Site::Cults3d, Some(t)) if crate::providers::cults::split_credentials(&t).is_none() => {
                    bail!("for Cults, use --token <username>:<api_key>")
                }
                (_, Some(t)) if !t.trim().is_empty() => t.trim().to_string(),
                (Site::Thingiverse, None) if !ctx.in_app => crate::providers::thingiverse::oauth_login().await?,
                (Site::Thingiverse, None) => bail!("the OAuth login needs your browser: use Settings → Thingiverse, or `login thingiverse --token <APP_TOKEN>`"),
                _ => bail!("this site needs --token <TOKEN> (see the README)"),
            };
            {
                let mut c = ctx.cfg.lock().await;
                c.tokens.insert(site.key().into(), t);
                c.save()?;
            }
            log_info!("connected to {}", site.key());
            writeln!(out, "Connected to {}.", site.key())?;
        }
        Cmd::Serve { .. } => {
            writeln!(out, "PrintSearch is already running ({}).", crate::net::url())?;
        }
        Cmd::Update => {
            let u = update::check(true).await?;
            writeln!(out, "Current version: {}", u.current)?;
            match &u.latest {
                None => writeln!(out, "No release published on GitHub yet ({}).", u.url)?,
                Some(v) if u.update_available => {
                    writeln!(out, "New version available: {v}\n{}", u.url)?;
                    if let Some(n) = &u.notes {
                        writeln!(out, "\n{n}")?;
                    }
                }
                Some(v) => writeln!(out, "You are up to date (latest published: {v}).")?,
            }
        }
        Cmd::Browser { choice } => match choice {
            None => {
                let current = ctx.cfg.lock().await.browser.clone();
                writeln!(out, "Selected: {}", current.as_deref().unwrap_or("auto"))?;
                for f in browser::detect() {
                    writeln!(out, "  {:<9} {}  ({})", f.id, f.name, f.path)?;
                }
                match browser::effective(current.as_deref()) {
                    Some(f) => writeln!(out, "In use: {} ({})", f.name, f.path)?,
                    None => writeln!(out, "No compatible browser found (Chrome, Edge, Brave, Vivaldi, Chromium).")?,
                }
            }
            Some(c) => {
                browser::validate_choice(&c)?;
                let stored = if c == "auto" { None } else { Some(c.clone()) };
                {
                    let mut cfg = ctx.cfg.lock().await;
                    cfg.browser = stored.clone();
                    cfg.save()?;
                }
                browser::set_choice(stored);
                log_info!("search browser set to {c}");
                writeln!(out, "Browser set to {c}.")?;
                if !ctx.in_app {
                    writeln!(out, "(A PrintSearch that is already running applies it after a restart, or from Settings.)")?;
                }
            }
        },
        Cmd::Like { site, id } => {
            if !site.can_like() {
                bail!("Like is not available for {}", site.key());
            }
            if !valid_id(&id) {
                bail!("invalid model id");
            }
            let t = ctx.cfg.lock().await.token_for(site).context("not connected: run `login` first")?;
            provider(site).like(&id, &t).await?;
            log_info!("liked {} {id}", site.key());
            writeln!(out, "Model {id} liked on {}.", site.key())?;
        }
        Cmd::Collect { site, collection, id } => {
            if !site.can_collect() {
                bail!("Collections are not available for {}", site.key());
            }
            if !valid_id(&id) || !valid_id(&collection) {
                bail!("invalid id");
            }
            let t = ctx.cfg.lock().await.token_for(site).context("not connected: run `login` first")?;
            provider(site).add_to_collection(&collection, &id, &t).await?;
            log_info!("added {} {id} to collection {collection}", site.key());
            writeln!(out, "Model {id} added to collection {collection}.")?;
        }
        Cmd::Admin { action } => match action {
            AdminAction::Status => {
                let c = ctx.cfg.lock().await;
                if c.accounts.is_empty() {
                    writeln!(out, "No account yet (single-user mode: everything is open on this computer).")?;
                }
                for a in &c.accounts {
                    writeln!(out, "{:<24} {}", a.username, a.role.key())?;
                }
                writeln!(out, "Network access: {} (guests may search: {})", if c.network.lan { "on" } else { "off" }, if c.network.guest_search { "yes" } else { "no" })?;
                writeln!(out, "First-start guide completed: {}", if c.setup_done { "yes" } else { "no" })?;
            }
            AdminAction::Reset => {
                if ctx.in_app {
                    bail!("run this command from a terminal, with PrintSearch stopped");
                }
                if probe_running().await {
                    bail!("PrintSearch is running: stop it first (`printsearch quit`), then run this command again");
                }
                let mut c = ctx.cfg.lock().await;
                let before = c.accounts.len();
                c.accounts.retain(|a| a.role != Role::Admin);
                if c.accounts.len() == before {
                    writeln!(out, "There is no administrator account.")?;
                } else {
                    c.network.lan = false; // nobody could administer the network setting any more
                    c.save()?;
                    log_info!("administrator accounts removed from the command line");
                    writeln!(out, "Administrator account(s) removed (network access turned off). Create a new administrator in the web interface (Settings).")?;
                }
            }
        },
        Cmd::Settings { action } => match action {
            SettingsAction::Export { path, secrets, library, user } => {
                let cfg = ctx.cfg.lock().await.clone();
                if ctx.in_app && secrets && !cfg.accounts.is_empty() {
                    bail!("to include the tokens, use the export button in the settings (it asks for your password) or run this command from a terminal");
                }
                let (own_tokens, person) = if cfg.accounts.is_empty() {
                    (cfg.tokens.clone(), None)
                } else if secrets || library || user.is_some() {
                    let st = store_for(&cfg, user.as_deref())?;
                    let name = cfg.account(user.as_deref().unwrap_or(&cfg.accounts[0].username)).map(|a| a.username.clone());
                    (st.load_profile()?.tokens, name)
                } else {
                    (Default::default(), None)
                };
                let lib = if library { Some(library::load_at(&store_for(&cfg, user.as_deref())?.library_path())?) } else { None };
                let body = serde_json::to_string_pretty(&crate::export::build(&cfg, &own_tokens, person.as_deref(), true, secrets, lib.as_ref()))?;
                let file = format!("printsearch-settings-{}.json", log::stamp_for_filename());
                let dest = match path.map(PathBuf::from) {
                    Some(p) if p.is_dir() => p.join(file),
                    Some(p) => p,
                    None => directories::UserDirs::new().and_then(|d| d.download_dir().map(|d| d.to_path_buf())).unwrap_or_else(|| PathBuf::from(".")).join(file),
                };
                write_private(&dest, &body, secrets).with_context(|| format!("could not write {}", dest.display()))?;
                log_info!("settings exported to a file (tokens: {secrets}, library: {library})");
                writeln!(out, "Settings exported to {}", dest.display())?;
                if secrets {
                    writeln!(out, "This file contains your connection tokens: keep it private.")?;
                }
            }
            SettingsAction::Import { path, dry_run, no_tokens, no_library, user } => {
                let cfg = ctx.cfg.lock().await.clone();
                if ctx.in_app && !cfg.accounts.is_empty() {
                    bail!("with accounts, use the import button in the settings (it imports into the account you are signed in with)");
                }
                let size = std::fs::metadata(&path).with_context(|| format!("cannot read {path}"))?.len();
                if size > crate::import::MAX_FILE_BYTES as u64 {
                    bail!("{path} is too large to be a settings file");
                }
                let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {path}"))?;
                let file: serde_json::Value = serde_json::from_str(&text).with_context(|| format!("{path} is not a valid JSON file"))?;
                let plan = crate::import::parse(&file, !no_tokens, !no_library).map_err(anyhow::Error::msg)?;
                let store = store_for(&cfg, user.as_deref())?;
                let lib_path = store.library_path();
                let report = match &plan.library {
                    Some(l) if dry_run => Some(library::load_at(&lib_path)?.merge_json(l)?),
                    Some(l) => Some(library::update_at(&lib_path, |lib| lib.merge_json(l))?),
                    None => None,
                };
                if !dry_run && !plan.tokens.is_empty() {
                    if cfg.accounts.is_empty() {
                        let mut c = ctx.cfg.lock().await;
                        for (site, token) in &plan.tokens {
                            c.tokens.insert(site.key().into(), token.clone());
                        }
                        c.save()?;
                    } else {
                        store.update_profile(|p| {
                            p.tokens.extend(plan.tokens.iter().map(|(s, t)| (s.key().to_string(), t.clone())));
                            Ok(())
                        })?;
                    }
                }
                let verb = if dry_run { "Would import" } else { "Imported" };
                let sites: Vec<_> = plan.tokens.iter().map(|(s, _)| s.key()).collect();
                writeln!(out, "{verb} {} connection(s){}", sites.len(), if sites.is_empty() { String::new() } else { format!(": {}", sites.join(", ")) })?;
                if let Some(r) = &report {
                    writeln!(out, "{verb} {} model(s), {} favourite(s), {} new collection(s), {} model(s) added to collections ({} entries skipped)", r.models, r.favorites, r.collections_created, r.collection_items, r.skipped)?;
                }
                if plan.ui != Default::default() {
                    writeln!(out, "The interface settings of the file (language, history, updates) apply from the settings page of the web interface only.")?;
                }
                for n in &plan.notes {
                    writeln!(out, "Note: {n}")?;
                }
                if dry_run {
                    writeln!(out, "Nothing was changed (--dry-run).")?;
                } else {
                    log_info!("settings imported from a file (connections: {}, library: {})", sites.len(), report.is_some());
                }
            }
        },
        Cmd::Favorites { user, action } => {
            let lib_path = store_for(&ctx.cfg.lock().await.clone(), user.as_deref())?.library_path();
            match action {
            None => {
                let lib = library::load_at(&lib_path)?;
                show_models(out, &lib, &lib.favorites)?;
                writeln!(out, "{} favourite(s)", lib.favorites.len())?;
            }
            Some(FavAction::Remove { site, id }) => {
                let key = library::key_of(site, &id);
                let was = library::update_at(&lib_path, |l| {
                    let was = l.is_favorite(&key);
                    l.remove_favorite(&key);
                    Ok(was)
                })?;
                if was {
                    log_info!("library: un-starred {key}");
                    writeln!(out, "Removed from the favourites.")?;
                } else {
                    writeln!(out, "This model is not in the favourites.")?;
                }
            }
            }
        }
        Cmd::Collections { user, action } => {
            let lib_path = store_for(&ctx.cfg.lock().await.clone(), user.as_deref())?.library_path();
            match action {
            None => {
                let lib = library::load_at(&lib_path)?;
                for c in &lib.collections {
                    writeln!(out, "{:<30} {} model(s)  (id: {})", c.name, c.items.len(), c.id)?;
                }
                writeln!(out, "{} collection(s)", lib.collections.len())?;
            }
            Some(ColAction::Show { name }) => {
                let lib = library::load_at(&lib_path)?;
                let c = lib.find_collection(&name)?;
                show_models(out, &lib, &c.items)?;
                writeln!(out, "{}: {} model(s)", c.name, c.items.len())?;
            }
            Some(ColAction::New { name }) => {
                let id = library::update_at(&lib_path, |l| l.create_collection(&name))?;
                log_info!("library: collection {id} created");
                writeln!(out, "Collection created (id: {id}).")?;
            }
            Some(ColAction::Rename { name, new_name }) => {
                library::update_at(&lib_path, |l| {
                    let id = l.find_collection(&name)?.id.clone();
                    l.rename_collection(&id, &new_name)
                })?;
                writeln!(out, "Renamed.")?;
            }
            Some(ColAction::Delete { name }) => {
                library::update_at(&lib_path, |l| {
                    let id = l.find_collection(&name)?.id.clone();
                    l.delete_collection(&id)
                })?;
                log_info!("library: collection deleted");
                writeln!(out, "Collection deleted.")?;
            }
            Some(ColAction::Remove { name, site, id }) => {
                let key = library::key_of(site, &id);
                library::update_at(&lib_path, |l| {
                    let cid = l.find_collection(&name)?.id.clone();
                    l.remove_from_collection(&cid, &key)
                })?;
                writeln!(out, "Removed from the collection.")?;
            }
            Some(ColAction::Export { path }) => {
                let lib = library::load_at(&lib_path)?;
                let file = format!("printsearch-library-{}.json", log::stamp_for_filename());
                let dest = match path.map(PathBuf::from) {
                    Some(p) if p.is_dir() => p.join(file),
                    Some(p) => p,
                    None => directories::UserDirs::new().and_then(|d| d.download_dir().map(|d| d.to_path_buf())).unwrap_or_else(|| PathBuf::from(".")).join(file),
                };
                std::fs::write(&dest, serde_json::to_string_pretty(&lib)?).with_context(|| format!("could not write {}", dest.display()))?;
                writeln!(out, "Library exported to {}", dest.display())?;
            }
            }
        }
        Cmd::Logs { action, lines, level } => match action {
            None => {
                let v = log::tail(lines, level);
                if v.is_empty() {
                    writeln!(out, "(no log entries)")?;
                }
                for l in v {
                    writeln!(out, "{l}")?;
                }
            }
            Some(LogsAction::Path) => writeln!(out, "{}", log::file_location())?,
            Some(LogsAction::Clear) => {
                log::clear();
                writeln!(out, "Log cleared.")?;
            }
            Some(LogsAction::Export { path }) => {
                let dest = path.map(PathBuf::from).map(|p| if p.is_dir() { p.join(format!("printsearch-logs-{}.txt", log::stamp_for_filename())) } else { p });
                let written = log::export_to(dest, &system_info(ctx).await).context("could not write the export")?;
                writeln!(out, "Log exported to {}", written.display())?;
            }
        },
        Cmd::Status => {
            writeln!(out, "{}", system_info(ctx).await)?;
            if ctx.in_app {
                writeln!(out, "Running: yes ({})", crate::net::url())?;
            } else {
                let up = probe_running().await;
                writeln!(out, "Running: {}", if up { "yes" } else { "no" })?;
            }
        }
        Cmd::Mcp => bail!("`printsearch mcp` is started by your MCP client, not from the console"),
        Cmd::Quit => {
            if ctx.in_app {
                crate::app::request_quit();
                writeln!(out, "PrintSearch is closing.")?;
            } else {
                let r = crate::providers::client().post(format!("{}/api/quit", crate::net::url())).timeout(Duration::from_secs(5)).send().await;
                match r {
                    Ok(resp) if resp.status().is_success() => writeln!(out, "PrintSearch is closing.")?,
                    _ => writeln!(out, "No running PrintSearch found.")?,
                }
            }
        }
    }
    Ok(())
}

async fn probe_running() -> bool {
    crate::providers::client()
        .get(format!("{}/api/status", crate::net::url()))
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Diagnostic header (version, system, browser, connected sites…). Contains no token.
pub async fn system_info(ctx: &Ctx) -> String {
    let c = ctx.cfg.lock().await.clone();
    let connected: Vec<&str> = Site::ALL.iter().filter(|s| c.token_for(**s).is_some()).map(|s| s.key()).collect();
    let in_use = match browser::effective(c.browser.as_deref()) {
        Some(f) => format!("{} ({})", f.name, f.path),
        None => "none found".into(),
    };
    let library = {
        let cfg = ctx.cfg.lock().await.clone();
        if cfg.accounts.is_empty() {
            library::load().map_or("unreadable".to_string(), |l| format!("{} favourite(s), {} collection(s)", l.favorites.len(), l.collections.len()))
        } else {
            format!("{} account(s), network access {}", cfg.accounts.len(), if cfg.network.lan { "on" } else { "off" })
        }
    };
    format!(
        "PrintSearch {}\nLibrary: {library}\nPlatform: {} {}\nBrowser choice: {} | in use: {}\nConnected sites: {}\nInterface language: {}\nLog file: {}",
        update::current(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        c.browser.as_deref().unwrap_or("auto"),
        in_use,
        if connected.is_empty() { "none".to_string() } else { connected.join(", ") },
        c.lang.as_deref().unwrap_or("en"),
        log::file_location()
    )
}

// ---------------------------------------------------------------------------------------------
// Built-in console: one line of text -> one command
// ---------------------------------------------------------------------------------------------

/// Splits a line like a simple shell: spaces, "double quotes" and 'single quotes'.
/// Inside "…", only \" and \\ are escapes (a Windows path such as "C:\Users\me" stays intact).
pub fn split_args(s: &str) -> Result<Vec<String>, String> {
    let (mut out, mut cur, mut in_tok, mut quote) = (Vec::new(), String::new(), false, None::<char>);
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if c == '\\' => match chars.peek() {
                Some(&n) if n == '"' || n == '\\' => {
                    cur.push(n);
                    chars.next();
                }
                _ => cur.push('\\'),
            },
            Some(_) => cur.push(c),
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    in_tok = true;
                }
                c if c.is_whitespace() => {
                    if in_tok {
                        out.push(std::mem::take(&mut cur));
                        in_tok = false;
                    }
                }
                _ => {
                    cur.push(c);
                    in_tok = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err("unclosed quote".into());
    }
    if in_tok {
        out.push(cur);
    }
    Ok(out)
}

/// Masks the value of --token so that the token never appears in the log.
fn redact(args: &[String]) -> String {
    let mut shown = Vec::with_capacity(args.len());
    let mut mask_next = false;
    for a in args {
        if mask_next {
            shown.push("***".to_string());
            mask_next = false;
        } else if a == "--token" {
            shown.push(a.clone());
            mask_next = true;
        } else if a.starts_with("--token=") {
            shown.push("--token=***".to_string());
        } else {
            shown.push(a.clone());
        }
    }
    shown.join(" ")
}

/// Runs a console line and returns the text to display.
pub async fn run_line(ctx: &Ctx, line: &str) -> String {
    let line = line.trim();
    if line.is_empty() {
        return String::new();
    }
    let args = match split_args(line) {
        Ok(a) => a,
        Err(e) => return format!("error: {e}\n"),
    };
    log_info!("console: {}", redact(&args));
    let cli = match Cli::try_parse_from(std::iter::once("printsearch".to_string()).chain(args)) {
        Ok(c) => c,
        Err(e) => return e.render().to_string(), // help, version or usage error
    };
    let Some(cmd) = cli.cmd else {
        return "Type `help` to list the commands.\n".into();
    };
    let mut out = String::new();
    if let Err(e) = execute(cmd, ctx, &mut out).await {
        let _ = writeln!(out, "error: {}", ctx.cfg.lock().await.scrub(&format!("{e:#}")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp(s: &str) -> Vec<String> {
        split_args(s).unwrap()
    }

    #[test]
    fn splits_words_and_quotes() {
        assert_eq!(sp("search benchy --limit 5"), ["search", "benchy", "--limit", "5"]);
        assert_eq!(sp(r#"search "phone stand" --price free"#), ["search", "phone stand", "--price", "free"]);
        assert_eq!(sp("search 'a b'  c"), ["search", "a b", "c"]);
        assert_eq!(sp("  "), Vec::<String>::new());
        assert_eq!(sp(r#"x """#), ["x", ""]);
    }

    #[test]
    fn keeps_windows_paths() {
        assert_eq!(sp(r#"logs export "C:\Users\me\log.txt""#), ["logs", "export", r"C:\Users\me\log.txt"]);
        assert_eq!(sp(r"logs export C:\Users\me\log.txt"), ["logs", "export", r"C:\Users\me\log.txt"]);
        assert_eq!(sp(r#"say "a \"quoted\" word""#), ["say", r#"a "quoted" word"#]);
    }

    #[test]
    fn unclosed_quote_is_an_error() {
        assert!(split_args("search \"oops").is_err());
    }

    #[test]
    fn tokens_are_redacted() {
        let a = sp("login printables --token SECRET123");
        assert!(!redact(&a).contains("SECRET123"));
        assert!(redact(&a).contains("--token ***"));
        let b = sp("login printables --token=SECRET123");
        assert!(!redact(&b).contains("SECRET123"));
    }

    #[test]
    fn parses_commands() {
        assert!(Cli::try_parse_from(["printsearch", "search", "vase", "--price", "free", "--sort", "likes"]).is_ok());
        assert!(Cli::try_parse_from(["printsearch", "logs", "-n", "20", "--level", "warn"]).is_ok());
        assert!(Cli::try_parse_from(["printsearch", "logs", "export", "out.txt"]).is_ok());
        assert!(Cli::try_parse_from(["printsearch", "bogus"]).is_err());
    }
}
