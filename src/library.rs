//! Local library: favourites (the ★) and named collections of the models found by searches.
//!
//! Everything lives in one file, `library.json`, in the application's data folder. Nothing here talks to a 3D-model
//! site: these favourites and collections belong to the user's computer, whatever the site (they are not the
//! online "likes" or the Thingiverse collections, which have their own commands).
//!
//! Each model is stored once (a snapshot of what the search returned, so the library can be shown offline) and is
//! referred to by its key `"<site>:<id>"` from the favourites and from the collections. A model that is no longer in
//! any of them is forgotten.
//!
//! The file is read, changed and written again on every operation (see [`update`]), so the running application and
//! the command line always see each other's changes.
use crate::providers::{Model, Site};
use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt, fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Upper bounds: the library is a personal tool, but a file that grows without limit would slow every click down.
pub const MAX_MODELS: usize = 10_000;
pub const MAX_COLLECTIONS: usize = 200;
pub const MAX_NAME_CHARS: usize = 60;

/// A mistake in what was asked (as opposed to a disk problem): reported to the user as is.
#[derive(Debug)]
pub struct Invalid(pub String);

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Invalid {}

fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(Invalid(msg.into()).into())
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub created: u64,
    /// Model keys, most recently added first
    #[serde(default)]
    pub items: Vec<String>,
}

/// What importing a library file changed (or, for a preview, would change).
#[derive(Serialize, Default, Debug, PartialEq, Eq)]
pub struct MergeReport {
    /// Models that were not in the library yet
    pub models: usize,
    pub favorites: usize,
    pub collections_created: usize,
    /// Models added to a collection (new or already existing one)
    pub collection_items: usize,
    /// Entries that could not be used (unknown site, invalid address, a limit reached…)
    pub skipped: usize,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Library {
    /// Every saved model, by key
    #[serde(default)]
    pub models: BTreeMap<String, Model>,
    /// Keys of the favourites, most recently starred first
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub collections: Vec<Collection>,
    #[serde(default)]
    next_id: u64,
    /// Something changed since the file was read: only then is it written again (not serialised)
    #[serde(skip)]
    dirty: bool,
}

pub fn key_of(site: Site, id: &str) -> String {
    format!("{}:{}", site.key(), id)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn truncate(s: &str, max: usize) -> String {
    s.trim().chars().filter(|c| !c.is_control()).take(max).collect()
}

fn is_web_url(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    (l.starts_with("https://") || l.starts_with("http://")) && s.len() <= 2000 && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// The model sent by the interface is untrusted input that will later be put in links and images: keep only what is
/// reasonable (web addresses only, bounded lengths).
fn clean(mut m: Model) -> Result<Model> {
    m.url = m.url.trim().replace(' ', "%20"); // a space in an address is common and harmless once encoded
    m.thumbnail = m.thumbnail.map(|t| t.trim().replace(' ', "%20"));
    if m.id.is_empty() || m.id.chars().count() > 200 || m.id.chars().any(char::is_control) {
        return invalid("invalid model id");
    }
    if !is_web_url(&m.url) {
        return invalid("invalid model address (an http or https link is expected)");
    }
    m.title = truncate(&m.title, 300);
    if m.title.is_empty() {
        m.title = "(untitled)".into();
    }
    m.author = truncate(&m.author, 200);
    m.thumbnail = m.thumbnail.filter(|t| is_web_url(t));
    m.price = m.price.filter(|p| p.is_finite() && *p >= 0.0);
    Ok(m)
}

fn clean_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() {
        return invalid("the collection name is empty");
    }
    if n.chars().count() > MAX_NAME_CHARS {
        return invalid(format!("the collection name is too long (at most {MAX_NAME_CHARS} characters)"));
    }
    if n.chars().any(char::is_control) {
        return invalid("the collection name contains invalid characters");
    }
    Ok(n.to_string())
}

impl Library {
    pub fn is_favorite(&self, key: &str) -> bool {
        self.favorites.iter().any(|k| k == key)
    }

    /// Makes the file coherent after a hand edit: no duplicate, no reference to a model that is not stored,
    /// no stored model that nothing refers to, and an identifier counter that cannot reuse an existing one.
    fn sanitize(&mut self) {
        let fingerprint = |l: &Library| (l.models.len(), l.favorites.len(), l.collections.len(), l.collections.iter().map(|c| c.items.len()).sum::<usize>());
        let before = fingerprint(self);
        let known: HashSet<String> = self.models.keys().cloned().collect();
        let mut seen = HashSet::new();
        self.favorites.retain(|k| known.contains(k) && seen.insert(k.clone()));
        let mut ids = HashSet::new();
        self.collections.retain(|c| !c.id.is_empty() && ids.insert(c.id.clone()));
        for c in &mut self.collections {
            let mut seen = HashSet::new();
            c.items.retain(|k| known.contains(k) && seen.insert(k.clone()));
        }
        let highest = self.collections.iter().filter_map(|c| c.id.strip_prefix('c')?.parse::<u64>().ok()).max().unwrap_or(0);
        self.next_id = self.next_id.max(highest);
        self.gc();
        if fingerprint(self) != before {
            self.dirty = true; // repaired: the file is written back with the next change
        }
    }

    /// Forgets the models that are neither favourites nor in a collection.
    fn gc(&mut self) {
        let used: HashSet<&String> = self.favorites.iter().chain(self.collections.iter().flat_map(|c| c.items.iter())).collect();
        let stale: Vec<String> = self.models.keys().filter(|k| !used.contains(k)).cloned().collect();
        self.dirty |= !stale.is_empty();
        for k in stale {
            self.models.remove(&k);
        }
    }

    /// Stores (or refreshes) the snapshot of a model and returns its key.
    fn store(&mut self, m: Model) -> Result<String> {
        let m = clean(m)?;
        let key = key_of(m.site, &m.id);
        if !self.models.contains_key(&key) && self.models.len() >= MAX_MODELS {
            return invalid(format!("the library is full ({MAX_MODELS} models): remove some first"));
        }
        if self.models.get(&key) != Some(&m) {
            self.models.insert(key.clone(), m);
            self.dirty = true;
        }
        Ok(key)
    }

    /// Stars (`on`) or un-stars a model. Asking for the state it already has changes nothing.
    pub fn set_favorite(&mut self, m: Model, on: bool) -> Result<()> {
        if on {
            let key = self.store(m)?;
            if !self.is_favorite(&key) {
                self.favorites.insert(0, key);
                self.dirty = true;
            }
        } else {
            let key = key_of(m.site, &m.id);
            self.remove_favorite(&key);
        }
        Ok(())
    }

    /// Adds what an exported library holds (`Export` of the settings, or `collections export`) to this one. Nothing is
    /// removed or replaced except the snapshot of a model that is in both: what is already here keeps its place
    /// (favourites and collection items of the file go after it), a collection with the same name (any case) is
    /// completed rather than duplicated. The file is untrusted: every model goes through the same checks as one sent
    /// by the interface, and an unusable entry is counted and skipped without stopping the rest.
    pub fn merge_json(&mut self, file: &Value) -> Result<MergeReport> {
        let Some(file) = file.as_object() else {
            return invalid("the library in this file is not valid");
        };
        let mut r = MergeReport::default();
        let had: HashSet<String> = self.models.keys().cloned().collect();
        let mut keys: HashMap<&str, String> = HashMap::new(); // key written in the file -> key used here
        for (k, v) in file.get("models").and_then(Value::as_object).into_iter().flatten() {
            match serde_json::from_value::<Model>(v.clone()).map_err(anyhow::Error::from).and_then(|m| self.store(m)) {
                Ok(real) => {
                    keys.insert(k, real);
                }
                Err(_) => r.skipped += 1,
            }
        }
        let resolve = |k: &Value| k.as_str().and_then(|k| keys.get(k)).cloned();
        for k in file.get("favorites").and_then(Value::as_array).into_iter().flatten() {
            match resolve(k) {
                Some(key) if !self.is_favorite(&key) => {
                    self.favorites.push(key);
                    self.dirty = true;
                    r.favorites += 1;
                }
                Some(_) => {}
                None => r.skipped += 1,
            }
        }
        for c in file.get("collections").and_then(Value::as_array).into_iter().flatten() {
            let Some(name) = c.get("name").and_then(Value::as_str).and_then(|n| clean_name(n).ok()) else {
                r.skipped += 1;
                continue;
            };
            let id = match self.collections.iter().find(|c| c.name.to_lowercase() == name.to_lowercase()) {
                Some(existing) => existing.id.clone(),
                None => match self.create_collection(&name) {
                    Ok(id) => {
                        r.collections_created += 1;
                        id
                    }
                    Err(_) => {
                        r.skipped += 1; // too many collections
                        continue;
                    }
                },
            };
            for k in c.get("items").and_then(Value::as_array).into_iter().flatten() {
                match resolve(k) {
                    Some(key) => {
                        let items = &mut self.collection_mut(&id)?.items;
                        if !items.contains(&key) {
                            items.push(key);
                            self.dirty = true;
                            r.collection_items += 1;
                        }
                    }
                    None => r.skipped += 1,
                }
            }
        }
        self.gc(); // a model that nothing of the file refers to is not kept
        r.models = self.models.keys().filter(|k| !had.contains(*k)).count();
        Ok(r)
    }

    /// Un-stars a model known by its key.
    pub fn remove_favorite(&mut self, key: &str) {
        let before = self.favorites.len();
        self.favorites.retain(|k| k != key);
        self.dirty |= self.favorites.len() != before;
        self.gc();
    }

    pub fn create_collection(&mut self, name: &str) -> Result<String> {
        let name = clean_name(name)?;
        if self.collections.len() >= MAX_COLLECTIONS {
            return invalid(format!("too many collections (at most {MAX_COLLECTIONS})"));
        }
        if self.collections.iter().any(|c| c.name.to_lowercase() == name.to_lowercase()) {
            return invalid("a collection with this name already exists");
        }
        self.next_id += 1;
        let id = format!("c{}", self.next_id);
        self.collections.push(Collection { id: id.clone(), name, created: now(), items: vec![] });
        self.dirty = true;
        Ok(id)
    }

    pub fn rename_collection(&mut self, id: &str, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        if self.collections.iter().any(|c| c.id != id && c.name.to_lowercase() == name.to_lowercase()) {
            return invalid("a collection with this name already exists");
        }
        let c = self.collection_mut(id)?;
        if c.name != name {
            c.name = name;
            self.dirty = true;
        }
        Ok(())
    }

    pub fn delete_collection(&mut self, id: &str) -> Result<()> {
        let before = self.collections.len();
        self.collections.retain(|c| c.id != id);
        if self.collections.len() == before {
            return invalid("unknown collection");
        }
        self.dirty = true;
        self.gc();
        Ok(())
    }

    /// Puts a model in a collection (at the top). Already there: nothing changes.
    pub fn add_to_collection(&mut self, id: &str, m: Model) -> Result<()> {
        self.collection_mut(id)?; // unknown collection: refuse before storing anything
        let key = self.store(m)?;
        let c = self.collection_mut(id)?;
        if !c.items.contains(&key) {
            c.items.insert(0, key);
            self.dirty = true;
        }
        Ok(())
    }

    pub fn remove_from_collection(&mut self, id: &str, key: &str) -> Result<()> {
        let c = self.collection_mut(id)?;
        let before = c.items.len();
        c.items.retain(|k| k != key);
        let removed = c.items.len() != before;
        self.dirty |= removed;
        self.gc();
        Ok(())
    }

    fn collection_mut(&mut self, id: &str) -> Result<&mut Collection> {
        match self.collections.iter_mut().find(|c| c.id == id) {
            Some(c) => Ok(c),
            None => invalid("unknown collection"),
        }
    }

    /// Finds a collection by identifier, else by name (ignoring case).
    pub fn find_collection(&self, name_or_id: &str) -> Result<&Collection> {
        let q = name_or_id.trim();
        self.collections
            .iter()
            .find(|c| c.id == q)
            .or_else(|| self.collections.iter().find(|c| c.name.to_lowercase() == q.to_lowercase()))
            .ok_or_else(|| Invalid(format!("no collection named {q:?}")).into())
    }
}

// ---------------------------------------------------------------------------------------------
// File
// ---------------------------------------------------------------------------------------------

pub fn path() -> Result<PathBuf> {
    let dirs = ProjectDirs::from("dev", "printsearch", "printsearch").context("data folder not found")?;
    let dir = dirs.data_local_dir();
    fs::create_dir_all(dir)?;
    Ok(dir.join("library.json"))
}

/// Reads the library. A missing file is an empty library. A file that cannot be understood is set aside
/// (`library.json.bad`, never deleted) and the library starts empty rather than blocking the application;
/// a file that cannot be *read* (permissions, disk) is an error, so that it is never overwritten by mistake.
pub fn load_from(p: &Path) -> Result<Library> {
    let text = match fs::read_to_string(p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Library::default()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", p.display())),
    };
    match serde_json::from_str::<Library>(&text) {
        Ok(mut lib) => {
            lib.sanitize();
            Ok(lib)
        }
        Err(e) => {
            let bad = p.with_extension("json.bad");
            let _ = fs::rename(p, &bad);
            crate::log::log_warn!("library.json unreadable ({e}); moved to {} and starting with an empty library", bad.display());
            Ok(Library::default())
        }
    }
}

/// Atomic write (temporary file, then rename): never a half-written library.
pub fn save_to(p: &Path, lib: &Library) -> Result<()> {
    let tmp = p.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(lib)?).with_context(|| format!("cannot write {}", tmp.display()))?;
    fs::rename(&tmp, p).with_context(|| format!("cannot replace {}", p.display()))?;
    Ok(())
}

pub fn load() -> Result<Library> {
    load_from(&path()?)
}

/// The library kept at this path (each account has its own, see profile.rs).
pub fn load_at(p: &Path) -> Result<Library> {
    load_from(p)
}

static LOCK: Mutex<()> = Mutex::new(());

/// Read, change, write: the one way to modify the library. Nothing is written when `f` fails.
pub fn update_at<R>(p: &Path, f: impl FnOnce(&mut Library) -> Result<R>) -> Result<R> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let p = p.to_path_buf();
    let mut lib = load_from(&p)?;
    let out = f(&mut lib)?;
    lib.sanitize();
    if lib.dirty {
        lib.dirty = false;
        save_to(&p, &lib)?; // a request that changes nothing (un-starring a model that is not starred…) writes nothing
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(site: Site, id: &str) -> Model {
        Model {
            site,
            id: id.into(),
            title: format!("Model {id}"),
            author: "someone".into(),
            url: format!("https://example.com/{id}"),
            thumbnail: Some("https://example.com/t.jpg".into()),
            price: Some(0.0),
            likes: Some(3),
            downloads: None,
        }
    }

    fn temp_file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("printsearch-test-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("library.json")
    }

    #[test]
    fn favourite_is_idempotent_and_newest_first() {
        let mut l = Library::default();
        l.set_favorite(model(Site::Printables, "1"), true).unwrap();
        l.set_favorite(model(Site::Printables, "1"), true).unwrap();
        l.set_favorite(model(Site::Thingiverse, "1"), true).unwrap(); // same id on another site = another model
        assert_eq!(l.favorites, ["thingiverse:1", "printables:1"]);
        assert_eq!(l.models.len(), 2);
        l.set_favorite(model(Site::Printables, "1"), false).unwrap();
        l.set_favorite(model(Site::Printables, "1"), false).unwrap(); // already off: fine
        assert_eq!(l.favorites, ["thingiverse:1"]);
        assert_eq!(l.models.len(), 1, "the model nobody refers to is forgotten");
    }

    #[test]
    fn only_real_changes_mark_the_library_as_changed() {
        let mut l = Library::default();
        l.set_favorite(model(Site::Printables, "1"), false).unwrap();
        assert!(!l.dirty, "un-starring a model that is not starred changes nothing");
        l.set_favorite(model(Site::Printables, "1"), true).unwrap();
        assert!(l.dirty);
        l.dirty = false;
        l.set_favorite(model(Site::Printables, "1"), true).unwrap();
        assert!(!l.dirty, "starring twice with the same data changes nothing");
        let mut newer = model(Site::Printables, "1");
        newer.likes = Some(99);
        l.set_favorite(newer, true).unwrap();
        assert!(l.dirty, "a fresher snapshot is worth saving");
        let c = l.create_collection("Vases").unwrap();
        l.dirty = false;
        l.add_to_collection(&c, model(Site::Printables, "1")).unwrap();
        assert!(l.dirty);
        l.dirty = false;
        l.add_to_collection(&c, model(Site::Printables, "1")).unwrap();
        l.remove_from_collection(&c, "printables:nope").unwrap();
        l.rename_collection(&c, "Vases").unwrap();
        assert!(!l.dirty, "adding twice, removing what is not there, renaming to the same name: nothing to write");
        l.remove_from_collection(&c, "printables:1").unwrap();
        assert!(l.dirty);
    }

    #[test]
    fn collections_hold_models_independently_of_favourites() {
        let mut l = Library::default();
        let a = l.create_collection("  Vases ").unwrap();
        let b = l.create_collection("Tools").unwrap();
        l.add_to_collection(&a, model(Site::Cults3d, "x")).unwrap();
        l.add_to_collection(&a, model(Site::Cults3d, "x")).unwrap(); // twice: once
        l.add_to_collection(&b, model(Site::Cults3d, "x")).unwrap();
        l.add_to_collection(&a, model(Site::Makerworld, "y")).unwrap();
        assert_eq!(l.collections[0].name, "Vases");
        assert_eq!(l.collections[0].items, ["makerworld:y", "cults3d:x"]);
        l.remove_from_collection(&a, "cults3d:x").unwrap();
        assert!(l.models.contains_key("cults3d:x"), "still in another collection");
        l.remove_from_collection(&b, "cults3d:x").unwrap();
        assert!(!l.models.contains_key("cults3d:x"));
        // a favourite keeps its model alive even when it leaves every collection
        l.set_favorite(model(Site::Makerworld, "y"), true).unwrap();
        l.delete_collection(&a).unwrap();
        assert!(l.models.contains_key("makerworld:y") && l.collections.len() == 1);
    }

    #[test]
    fn names_are_checked() {
        let mut l = Library::default();
        let a = l.create_collection("Vases").unwrap();
        assert!(l.create_collection("vases").is_err(), "case-insensitive duplicate");
        assert!(l.create_collection("   ").is_err());
        assert!(l.create_collection(&"x".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert!(l.create_collection("bad\nname").is_err());
        let b = l.create_collection("Tools").unwrap();
        assert!(l.rename_collection(&b, "VASES").is_err());
        l.rename_collection(&a, "vases").unwrap(); // renaming to its own name with another case is fine
        l.rename_collection(&b, "Tools 2").unwrap();
        assert_eq!(l.find_collection("tools 2").unwrap().id, b);
        assert_eq!(l.find_collection(&a).unwrap().name, "vases");
        assert!(l.find_collection("nope").is_err());
        assert!(l.delete_collection("zzz").is_err());
        assert!(l.add_to_collection("zzz", model(Site::Thangs, "1")).is_err());
        assert!(l.models.is_empty(), "a refused request stores nothing");
    }

    #[test]
    fn untrusted_models_are_cleaned_or_refused() {
        let mut l = Library::default();
        let mut m = model(Site::Thangs, "1");
        m.url = "javascript:alert(1)".into();
        assert!(l.set_favorite(m, true).is_err(), "only web links may be stored");
        let mut m = model(Site::Thangs, "3");
        m.url = "https://x.test/a b".into();
        l.set_favorite(m, true).unwrap();
        assert_eq!(l.models["thangs:3"].url, "https://x.test/a%20b");
        let mut m = model(Site::Thangs, "2");
        m.thumbnail = Some("javascript:alert(1)".into());
        m.title = format!("  {}\n", "t".repeat(500));
        m.price = Some(f64::NAN);
        l.set_favorite(m, true).unwrap();
        let s = &l.models["thangs:2"];
        assert!(s.thumbnail.is_none() && s.price.is_none() && s.title.chars().count() == 300);
        let mut m = model(Site::Thangs, "");
        assert!(l.set_favorite(m.clone(), true).is_err());
        m.id = "a\u{0}b".into();
        assert!(l.set_favorite(m, true).is_err());
    }

    #[test]
    fn size_limit_is_enforced() {
        let mut l = Library::default();
        for i in 0..MAX_MODELS {
            l.models.insert(format!("printables:{i}"), model(Site::Printables, &i.to_string()));
            l.favorites.push(format!("printables:{i}"));
        }
        assert!(l.set_favorite(model(Site::Thangs, "new"), true).is_err());
        l.set_favorite(model(Site::Printables, "5"), true).unwrap(); // refreshing a known model is not growth
    }

    #[test]
    fn file_round_trip_and_atomic_write() {
        let p = temp_file("roundtrip");
        assert!(load_from(&p).unwrap().favorites.is_empty(), "no file = empty library");
        let mut l = Library::default();
        l.set_favorite(model(Site::Printables, "1"), true).unwrap();
        let c = l.create_collection("Vases").unwrap();
        l.add_to_collection(&c, model(Site::Cults3d, "2")).unwrap();
        save_to(&p, &l).unwrap();
        assert!(!p.with_extension("json.tmp").exists());
        let back = load_from(&p).unwrap();
        assert_eq!(back.favorites, ["printables:1"]);
        assert_eq!(back.collections[0].items, ["cults3d:2"]);
        assert_eq!(back.models["cults3d:2"].title, "Model 2");
        // the identifier counter survives, so a deleted collection's id is not reused
        let mut back = back;
        back.delete_collection(&c).unwrap();
        assert_ne!(back.create_collection("Again").unwrap(), c);
    }

    #[test]
    fn corrupted_file_is_set_aside_not_lost() {
        let p = temp_file("corrupt");
        fs::write(&p, "{ not json").unwrap();
        let l = load_from(&p).unwrap();
        assert!(l.models.is_empty());
        assert!(!p.exists());
        assert_eq!(fs::read_to_string(p.with_extension("json.bad")).unwrap(), "{ not json");
    }

    #[test]
    fn hand_edited_file_is_repaired_on_load() {
        let p = temp_file("repair");
        let m = serde_json::to_value(model(Site::Printables, "1")).unwrap();
        let orphan = serde_json::to_value(model(Site::Printables, "orphan")).unwrap();
        let doc = serde_json::json!({
            "models": { "printables:1": m, "printables:orphan": orphan },
            "favorites": ["printables:1", "printables:1", "printables:missing"],
            "collections": [
                { "id": "c7", "name": "A", "items": ["printables:1", "printables:gone"] },
                { "id": "c7", "name": "dup id", "items": [] }
            ]
        });
        fs::write(&p, doc.to_string()).unwrap();
        let mut l = load_from(&p).unwrap();
        assert_eq!(l.favorites, ["printables:1"]);
        assert_eq!(l.collections.len(), 1);
        assert_eq!(l.collections[0].items, ["printables:1"]);
        assert!(!l.models.contains_key("printables:orphan"));
        assert_eq!(l.create_collection("B").unwrap(), "c8", "the counter starts after the highest existing id");
    }

    fn exported() -> Value {
        let mut l = Library::default();
        l.set_favorite(model(Site::Atomm, "7"), true).unwrap();
        l.set_favorite(model(Site::Printables, "1"), true).unwrap();
        let c = l.create_collection("Coasters").unwrap();
        l.add_to_collection(&c, model(Site::Atomm, "7")).unwrap();
        l.add_to_collection(&c, model(Site::Makerworld, "9")).unwrap();
        serde_json::to_value(&l).unwrap() // exactly what an export writes
    }

    #[test]
    fn import_into_an_empty_library_restores_everything() {
        let mut l = Library::default();
        let r = l.merge_json(&exported()).unwrap();
        assert_eq!(r, MergeReport { models: 3, favorites: 2, collections_created: 1, collection_items: 2, skipped: 0 });
        assert_eq!(l.favorites, ["printables:1", "atomm:7"]);
        assert_eq!(l.collections[0].items, ["makerworld:9", "atomm:7"]);
    }

    #[test]
    fn import_adds_to_what_is_there_and_twice_changes_nothing() {
        let mut l = Library::default();
        l.set_favorite(model(Site::Thingiverse, "5"), true).unwrap();
        let c = l.create_collection("coasters").unwrap(); // same name, other case: completed, not duplicated
        l.add_to_collection(&c, model(Site::Thingiverse, "5")).unwrap();
        l.merge_json(&exported()).unwrap();
        assert_eq!(l.collections.len(), 1);
        assert_eq!(l.favorites[0], "thingiverse:5", "what was here keeps its place");
        assert_eq!(l.collections[0].items[0], "thingiverse:5");
        assert_eq!(l.collections[0].items.len(), 3);
        l.dirty = false;
        let again = l.merge_json(&exported()).unwrap();
        assert_eq!(again, MergeReport::default());
        assert!(!l.dirty, "nothing to write the second time");
    }

    #[test]
    fn import_skips_what_it_cannot_use_and_keeps_the_rest() {
        let file = serde_json::json!({
            "models": {
                "atomm:1": { "site": "atomm", "id": "1", "title": "Good", "author": "", "url": "https://www.atomm.com/project/1-x" },
                "nosite:2": { "site": "nosuchsite", "id": "2", "title": "x", "author": "", "url": "https://example.com/2" },
                "atomm:3": { "site": "atomm", "id": "3", "title": "Bad link", "author": "", "url": "javascript:alert(1)" }
            },
            "favorites": ["atomm:1", "nosite:2", "atomm:3", "missing:4", 42],
            "collections": [{ "id": "c1", "name": "  ", "items": ["atomm:1"] }, { "id": "c2", "name": "Ok", "items": ["atomm:1", "atomm:3"] }]
        });
        let mut l = Library::default();
        let r = l.merge_json(&file).unwrap();
        assert_eq!((r.models, r.favorites, r.collections_created, r.collection_items), (1, 1, 1, 1));
        assert!(r.skipped >= 6, "{r:?}");
        assert!(l.models.keys().eq(["atomm:1"]));
        assert!(Library::default().merge_json(&serde_json::json!([1, 2])).is_err());
    }

    #[test]
    fn import_respects_the_limit_on_collections() {
        let mut l = Library::default();
        for i in 0..MAX_COLLECTIONS {
            l.create_collection(&format!("c{i}")).unwrap();
        }
        let r = l.merge_json(&exported()).unwrap();
        assert_eq!((r.collections_created, l.collections.len()), (0, MAX_COLLECTIONS));
        assert!(r.skipped > 0);
    }
}
