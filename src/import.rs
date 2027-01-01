//! Import of a settings file written by `export.rs` (the "Export" button of the settings, or `settings export`).
//!
//! The file is untrusted input: it may have been edited by hand, come from another version or from someone else.
//! Only what a person may safely set for themselves is taken from it:
//!
//! * the connection tokens (only when the file holds them, only for the sites that have a connection, and
//!   checked like a token typed in the settings);
//! * the favourites and collections, **added** to the current library (see `Library::merge_json`);
//! * the settings of the interface (language, search history on/off, automatic update check).
//!
//! What belongs to the whole application is deliberately never imported, whoever asks: network access, the list
//! of accounts (the file has no password hash, and opening the application to the network must stay a deliberate
//! act) and the search browser (it names a program to run). They are reported as ignored.
use crate::providers::{cults, Site};
use serde::Serialize;
use serde_json::{json, Value};

/// Newest format of the file that this version can read (`"printsearch_settings"` in the file).
pub const SUPPORTED_FORMAT: u64 = 2;
/// Larger than any real export (the library is limited to 10 000 models), small enough not to exhaust memory.
pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;

/// The settings kept by the browser (the server cannot apply them, the interface does).
#[derive(Serialize, Default, Debug, PartialEq, Eq)]
pub struct UiSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_history_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic_update_check: Option<bool>,
}

impl UiSettings {
    fn is_empty(&self) -> bool {
        *self == UiSettings::default()
    }
}

/// What a file asks for, once checked. Nothing has been changed yet.
#[derive(Debug)]
pub struct Plan {
    pub tokens: Vec<(Site, String)>,
    /// The `library` object of the file, to be given to `Library::merge_json`
    pub library: Option<Value>,
    pub ui: UiSettings,
    /// Things the person should know: what was ignored and why
    pub notes: Vec<String>,
}

fn check_token(site: &str, value: &Value) -> Result<(Site, String), String> {
    let site = Site::from_key(site).ok_or("unknown site")?;
    if !site.supports_account() {
        return Err("this site is searched without a connection".into());
    }
    let token = value.as_str().ok_or("not a text")?.trim();
    if token.is_empty() || token.len() > 4096 || token.chars().any(char::is_control) {
        return Err("empty or invalid".into());
    }
    if site == Site::Cults3d && cults::split_credentials(token).is_none() {
        return Err("a Cults connection is \"username:key\"".into());
    }
    Ok((site, token.to_string()))
}

/// Reads and checks a file. `tokens` / `library`: what the person chose to import (the interface settings come with it).
pub fn parse(file: &Value, tokens: bool, library: bool) -> Result<Plan, String> {
    let format = file
        .get("printsearch_settings")
        .and_then(Value::as_u64)
        .filter(|v| *v >= 1)
        .ok_or("this is not a PrintSearch settings file (one written by Export in the settings)")?;
    if format > SUPPORTED_FORMAT {
        return Err(format!("this file was written by a newer PrintSearch (format {format}): update PrintSearch, then try again"));
    }
    let mut plan = Plan { tokens: vec![], library: None, ui: UiSettings::default(), notes: vec![] };

    if tokens {
        match file.get("tokens").and_then(Value::as_object) {
            Some(map) => {
                for (site, value) in map {
                    match check_token(site, value) {
                        Ok(t) => plan.tokens.push(t),
                        Err(why) => plan.notes.push(format!("connection \"{site}\" ignored: {why}")),
                    }
                }
            }
            None if file.get("connected_sites").is_some() => {
                plan.notes.push("the file lists the connected sites but holds no token (it was exported without them): no connection restored".into());
            }
            None => {}
        }
    }
    if library {
        match file.get("library") {
            Some(l) if l.is_object() => plan.library = Some(l.clone()),
            Some(_) => plan.notes.push("the library of the file is not valid: ignored".into()),
            None => plan.notes.push("the file holds no library (it was exported without it)".into()),
        }
    }
    if let Some(ui) = file.get("ui").and_then(Value::as_object) {
        plan.ui.language = ui.get("language").and_then(Value::as_str).filter(|l| ["en", "fr", "de"].contains(l)).map(str::to_string);
        plan.ui.search_history_enabled = ui.get("search_history_enabled").and_then(Value::as_bool);
        plan.ui.automatic_update_check = ui.get("automatic_update_check").and_then(Value::as_bool);
    }
    if file.get("server").is_some() {
        plan.notes.push("the settings of the whole application (network access, accounts, search browser) are never imported: change them in the settings".into());
    }
    Ok(plan)
}

/// The answer of the API: what was (or, for a preview, would be) imported.
pub fn summary(plan: &Plan, library: Option<&crate::library::MergeReport>, applied: bool) -> Value {
    json!({
        "ok": true,
        "applied": applied,
        "tokens": plan.tokens.iter().map(|(s, _)| s.key()).collect::<Vec<_>>(),
        "library": library,
        "ui": if plan.ui.is_empty() { Value::Null } else { json!(plan.ui) },
        "notes": plan.notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Value {
        json!({
            "printsearch_settings": 2,
            "connected_sites": ["thingiverse", "cults3d"],
            "tokens": { "thingiverse": " TOKEN ", "cults3d": "alice:KEY", "makerworld": "x", "atomm": "y", "nosuch": "z", "myminifactory": "" },
            "library": { "models": {}, "favorites": [], "collections": [] },
            "ui": { "language": "fr", "search_history_enabled": false, "automatic_update_check": true },
            "server": { "network": { "lan": true }, "search_browser": "/bin/evil", "accounts": [] }
        })
    }

    #[test]
    fn a_good_file_is_read_and_each_token_is_checked() {
        let p = parse(&file(), true, true).unwrap();
        let sites: Vec<_> = p.tokens.iter().map(|(s, t)| (s.key(), t.as_str())).collect();
        assert_eq!(sites, [("cults3d", "alice:KEY"), ("makerworld", "x"), ("thingiverse", "TOKEN")]);
        assert!(p.library.is_some());
        assert_eq!(p.ui, UiSettings { language: Some("fr".into()), search_history_enabled: Some(false), automatic_update_check: Some(true) });
        let notes = p.notes.join(" | ");
        for ignored in ["atomm", "nosuch", "myminifactory", "whole application"] {
            assert!(notes.contains(ignored), "{ignored} should be reported: {notes}");
        }
    }

    #[test]
    fn the_application_wide_settings_are_never_imported() {
        let p = parse(&file(), true, true).unwrap();
        let out = summary(&p, None, true).to_string();
        assert!(!out.contains("evil"), "{out}");
        assert!(summary(&p, None, true)["tokens"].to_string().contains("thingiverse"));
    }

    #[test]
    fn what_the_person_did_not_choose_is_left_alone() {
        let p = parse(&file(), false, false).unwrap();
        assert!(p.tokens.is_empty() && p.library.is_none());
        assert_eq!(p.ui.language.as_deref(), Some("fr"));
        let summary = summary(&p, None, false);
        assert_eq!((summary["tokens"].as_array().unwrap().len(), summary["applied"].as_bool()), (0, Some(false)));
    }

    #[test]
    fn a_file_without_secrets_or_library_says_so() {
        let f = json!({ "printsearch_settings": 2, "connected_sites": ["thingiverse"], "includes": { "tokens": false, "library": false } });
        let p = parse(&f, true, true).unwrap();
        assert!(p.tokens.is_empty() && p.library.is_none());
        assert_eq!(p.notes.len(), 2, "{:?}", p.notes);
        assert!(summary(&p, None, true)["ui"].is_null());
    }

    #[test]
    fn other_files_are_refused_with_a_clear_message() {
        for bad in [json!({}), json!([1]), json!("x"), json!({ "printsearch_settings": "2" }), json!({ "printsearch_settings": 0 })] {
            assert!(parse(&bad, true, true).unwrap_err().contains("not a PrintSearch settings file"), "{bad}");
        }
        assert!(parse(&json!({ "printsearch_settings": 3 }), true, true).unwrap_err().contains("newer PrintSearch"));
        assert!(parse(&json!({ "printsearch_settings": 1 }), true, true).is_ok(), "the first format is still read");
    }

    #[test]
    fn unsupported_values_are_dropped() {
        let f = json!({ "printsearch_settings": 2, "ui": { "language": "xx", "search_history_enabled": "yes" }, "library": 5 });
        let p = parse(&f, true, true).unwrap();
        assert_eq!(p.ui, UiSettings::default());
        assert!(p.library.is_none() && p.notes.iter().any(|n| n.contains("not valid")));
    }
}
