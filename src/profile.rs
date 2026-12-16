//! What belongs to one person: the favourites and collections (library.json), and profile.json (search history, likes
//! and connections to the sites). The computer's own owner, when there are no accounts, uses the data folder itself;
//! each account has its own folder `users/<name>/`, so that accounts never see each other's data.
use crate::config::{Config, Role};
use anyhow::{bail, Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const MAX_HISTORY: usize = 20;
pub const MAX_LIKES: usize = 5000;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Profile {
    /// Connections to the sites (Cults: "user:key"): used for this person's searches, likes and collections
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
    /// Recent searches, most recent first
    #[serde(default)]
    pub history: Vec<String>,
    /// Models liked on their site from here, as "site:id", most recent first
    #[serde(default)]
    pub likes: Vec<String>,
}

impl Profile {
    /// Keeps at most 20 non-empty, short, distinct searches.
    pub fn set_history(&mut self, items: Vec<String>) {
        let mut out: Vec<String> = Vec::new();
        for q in items {
            let q: String = q.trim().chars().filter(|c| !c.is_control()).take(200).collect();
            if !q.is_empty() && !out.iter().any(|x| x.to_lowercase() == q.to_lowercase()) {
                out.push(q);
            }
            if out.len() == MAX_HISTORY {
                break;
            }
        }
        self.history = out;
    }

    pub fn add_like(&mut self, key: &str) {
        self.likes.retain(|k| k != key);
        self.likes.insert(0, key.to_string());
        self.likes.truncate(MAX_LIKES);
    }

    /// The configuration as this person sees it: their own connections instead of the computer's.
    pub fn config_view(&self, base: &Config) -> Config {
        Config { tokens: self.tokens.clone(), browser: base.browser.clone(), lang: base.lang.clone(), ..Config::default() }
    }
}

/// Where one person's files are.
#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

fn data_dir() -> Result<PathBuf> {
    let dirs = ProjectDirs::from("dev", "printsearch", "printsearch").context("data folder not found")?;
    let d = dirs.data_local_dir().to_path_buf();
    fs::create_dir_all(&d)?;
    Ok(d)
}

impl Store {
    /// The computer's owner (no accounts yet): the data folder itself.
    pub fn host() -> Result<Store> {
        Ok(Store { dir: data_dir()? })
    }

    /// An account. The name is checked again here: it becomes a folder name.
    pub fn user(username: &str) -> Result<Store> {
        crate::admin::check_username(username).map_err(anyhow::Error::msg)?;
        let dir = data_dir()?.join("users").join(username.to_lowercase());
        fs::create_dir_all(&dir)?;
        Ok(Store { dir })
    }

    #[cfg(test)]
    pub fn at(dir: PathBuf) -> Store {
        fs::create_dir_all(&dir).unwrap();
        Store { dir }
    }

    pub fn library_path(&self) -> PathBuf {
        self.dir.join("library.json")
    }

    fn profile_path(&self) -> PathBuf {
        self.dir.join("profile.json")
    }

    pub fn load_profile(&self) -> Result<Profile> {
        load_profile_from(&self.profile_path())
    }

    /// Read, change, write (nothing is written when `f` fails or changes nothing).
    pub fn update_profile<R>(&self, f: impl FnOnce(&mut Profile) -> Result<R>) -> Result<R> {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = self.profile_path();
        let mut prof = load_profile_from(&p)?;
        let before = prof.clone();
        let out = f(&mut prof)?;
        if prof != before {
            save_profile_to(&p, &prof)?;
        }
        Ok(out)
    }

    /// Deletes everything this account owns. Never the computer's own data folder.
    pub fn delete_user_data(username: &str) -> Result<()> {
        crate::admin::check_username(username).map_err(anyhow::Error::msg)?;
        let dir = data_dir()?.join("users").join(username.to_lowercase());
        if dir.is_dir() {
            fs::remove_dir_all(&dir).with_context(|| format!("cannot delete {}", dir.display()))?;
        }
        Ok(())
    }

    /// The first account takes over what the computer's owner had before accounts existed (library, likes, history,
    /// connections). Nothing is overwritten: when the account already has files, they win.
    pub fn adopt(&self, from: &Store, tokens: BTreeMap<String, String>) -> Result<()> {
        if self.dir == from.dir {
            bail!("an account cannot adopt itself");
        }
        let (src_lib, dst_lib) = (from.library_path(), self.library_path());
        if src_lib.exists() && !dst_lib.exists() {
            move_file(&src_lib, &dst_lib)?;
        }
        let mut theirs = from.load_profile()?;
        theirs.tokens.extend(tokens);
        self.update_profile(|p| {
            if p.tokens.is_empty() {
                p.tokens = theirs.tokens.clone();
            }
            if p.history.is_empty() {
                p.history = theirs.history.clone();
            }
            if p.likes.is_empty() {
                p.likes = theirs.likes.clone();
            }
            Ok(())
        })?;
        let src_prof = from.profile_path();
        if src_prof.exists() {
            fs::remove_file(&src_prof).ok();
        }
        Ok(())
    }
}

/// What the computer's owner kept at the top of the data folder (library, history, likes) and in the configuration
/// (connections to the sites) moves to the first administrator, who is that same person. A released 0.3.5 has no account
/// yet: its data moves when the first account is created (see `admin_create`); this covers the leftovers, for example a
/// development build that had a single administrator. Does nothing when there is no account, or when nothing is left to move, so it can run
/// at every start. Returns `true` when the configuration changed and must be saved.
pub fn adopt_legacy_data(cfg: &mut Config, host: &Store, user_store: impl Fn(&str) -> Result<Store>) -> Result<bool> {
    if cfg.accounts.is_empty() || !(host.library_path().exists() || host.profile_path().exists() || !cfg.tokens.is_empty()) {
        return Ok(false);
    }
    let owner = cfg.accounts.iter().find(|a| a.role == Role::Admin).unwrap_or(&cfg.accounts[0]).username.clone();
    user_store(&owner)?.adopt(host, cfg.tokens.clone())?;
    let changed = !cfg.tokens.is_empty();
    cfg.tokens.clear();
    Ok(changed)
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    if fs::rename(from, to).is_err() {
        fs::copy(from, to).with_context(|| format!("cannot copy {}", from.display()))?;
        fs::remove_file(from).ok();
    }
    Ok(())
}

static LOCK: Mutex<()> = Mutex::new(());

fn load_profile_from(p: &Path) -> Result<Profile> {
    let text = match fs::read_to_string(p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Profile::default()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", p.display())),
    };
    match serde_json::from_str::<Profile>(&text) {
        Ok(mut prof) => {
            let h = std::mem::take(&mut prof.history);
            prof.set_history(h);
            prof.likes.truncate(MAX_LIKES);
            Ok(prof)
        }
        Err(e) => {
            let bad = p.with_extension("json.bad");
            let _ = fs::rename(p, &bad);
            crate::log::log_warn!("profile.json unreadable ({e}); moved to {} and starting empty", bad.display());
            Ok(Profile::default())
        }
    }
}

/// Atomic write; readable by its owner only (it holds tokens).
fn save_profile_to(p: &Path, prof: &Profile) -> Result<()> {
    let tmp = p.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(prof)?).with_context(|| format!("cannot write {}", tmp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, p).with_context(|| format!("cannot replace {}", p.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("printsearch-profile-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::at(dir)
    }

    #[test]
    fn history_is_cleaned() {
        let mut p = Profile::default();
        let mut items: Vec<String> = vec!["  benchy ".into(), "BENCHY".into(), "".into(), "   ".into(), "vase\nspiral".into(), "x".repeat(300)];
        items.extend((0..40).map(|i| format!("q{i}")));
        p.set_history(items);
        assert_eq!(p.history.len(), MAX_HISTORY);
        assert_eq!(&p.history[..2], ["benchy", "vasespiral"], "trimmed, case-insensitive duplicates dropped, control characters removed");
        assert_eq!(p.history[2].chars().count(), 200);
    }

    #[test]
    fn likes_are_newest_first_without_duplicates() {
        let mut p = Profile::default();
        p.add_like("printables:1");
        p.add_like("thingiverse:2");
        p.add_like("printables:1");
        assert_eq!(p.likes, ["printables:1", "thingiverse:2"]);
    }

    #[test]
    fn config_view_carries_only_this_persons_connections() {
        let mut base = Config::default();
        base.tokens.insert("thingiverse".into(), "HOST-TOKEN".into());
        base.browser = Some("chromium".into());
        let mut p = Profile::default();
        p.tokens.insert("printables".into(), "MY-TOKEN".into());
        let v = p.config_view(&base);
        assert_eq!(v.tokens.len(), 1);
        assert_eq!(v.tokens["printables"], "MY-TOKEN");
        assert!(!v.tokens.contains_key("thingiverse") && v.accounts.is_empty());
        assert_eq!(v.browser.as_deref(), Some("chromium"));
    }

    #[test]
    fn profile_is_written_only_when_it_changes_and_privately() {
        let s = store("write");
        assert!(s.load_profile().unwrap().history.is_empty());
        s.update_profile(|_| Ok(())).unwrap();
        assert!(!s.profile_path().exists(), "nothing changed: nothing written");
        s.update_profile(|p| {
            p.tokens.insert("thingiverse".into(), "T".into());
            p.add_like("printables:1");
            Ok(())
        })
        .unwrap();
        assert_eq!(s.load_profile().unwrap().likes, ["printables:1"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(s.profile_path()).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(s.update_profile(|_| -> Result<()> { bail!("refused") }).is_err());
        assert_eq!(s.load_profile().unwrap().likes.len(), 1);
    }

    #[test]
    fn corrupted_profile_is_set_aside() {
        let s = store("corrupt");
        fs::write(s.profile_path(), "{ nope").unwrap();
        assert_eq!(s.load_profile().unwrap(), Profile::default());
        assert_eq!(fs::read_to_string(s.profile_path().with_extension("json.bad")).unwrap(), "{ nope");
    }

    #[test]
    fn stores_are_separate_and_names_cannot_escape() {
        assert!(Store::user("../etc").is_err());
        assert!(Store::user("a/b").is_err());
        assert!(Store::user("..").is_err());
        assert!(Store::delete_user_data("../x").is_err());
        let (a, b) = (store("sep-a"), store("sep-b"));
        a.update_profile(|p| {
            p.add_like("printables:1");
            Ok(())
        })
        .unwrap();
        assert!(b.load_profile().unwrap().likes.is_empty());
    }

    #[test]
    fn upgrade_gives_the_old_data_to_the_first_administrator() {
        use crate::config::Account;
        let (host, boss, other) = (store("up-host"), store("up-boss"), store("up-other"));
        fs::write(host.library_path(), r#"{"favorites":[],"models":{},"collections":[]}"#).unwrap();
        host.update_profile(|p| {
            p.add_like("printables:9");
            Ok(())
        })
        .unwrap();
        let acc = |name: &str, role| Account { username: name.into(), hash: "h".into(), role, created: 0 };
        let mut cfg = Config::default();
        cfg.tokens.insert("thingiverse".into(), "OLD-TOKEN".into());
        let pick = |n: &str| Ok(if n == "boss" { boss.clone() } else { other.clone() });
        // no account yet: single-user mode, nothing moves
        assert!(!adopt_legacy_data(&mut cfg, &host, pick).unwrap() && host.library_path().exists() && cfg.tokens.len() == 1);
        // a normal account listed first and the administrator second: the administrator takes over
        cfg.accounts = vec![acc("other", Role::User), acc("boss", Role::Admin)];
        assert!(adopt_legacy_data(&mut cfg, &host, pick).unwrap(), "the configuration changed (tokens moved out of it)");
        assert!(cfg.tokens.is_empty() && boss.library_path().exists() && !host.library_path().exists());
        let p = boss.load_profile().unwrap();
        assert_eq!((p.likes.as_slice(), p.tokens["thingiverse"].as_str()), (&["printables:9".to_string()][..], "OLD-TOKEN"));
        assert!(other.load_profile().unwrap() == Profile::default() && !other.library_path().exists(), "nobody else gets anything");
        // running it at every start is harmless
        assert!(!adopt_legacy_data(&mut cfg, &host, pick).unwrap());
    }

    #[test]
    fn first_account_adopts_the_owners_data() {
        let (host, acc) = (store("adopt-host"), store("adopt-acc"));
        fs::write(host.library_path(), r#"{"favorites":[],"models":{},"collections":[]}"#).unwrap();
        host.update_profile(|p| {
            p.set_history(vec!["benchy".into()]);
            p.add_like("printables:9");
            Ok(())
        })
        .unwrap();
        let mut tokens = BTreeMap::new();
        tokens.insert("thingiverse".to_string(), "T".to_string());
        acc.adopt(&host, tokens).unwrap();
        assert!(acc.library_path().exists() && !host.library_path().exists(), "the library moved");
        let p = acc.load_profile().unwrap();
        assert_eq!((p.history.as_slice(), p.likes.as_slice(), p.tokens["thingiverse"].as_str()), (&["benchy".to_string()][..], &["printables:9".to_string()][..], "T"));
        assert!(!host.profile_path().exists(), "nothing left behind for the next person");
        assert!(acc.adopt(&acc, BTreeMap::new()).is_err());
    }
}
