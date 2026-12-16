//! Export of the settings: one JSON file that documents (and lets you keep a copy of) how PrintSearch is set up for one person.
//!
//! By default nothing secret leaves: the connections are listed by site name only. The tokens are included only
//! when asked for, and no password (or its hash) is ever included. What belongs to the whole application (language of the tray
//! menu, search browser, network access, list of accounts) is included for administrators only.
use crate::config::Config;
use crate::library::Library;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// `own_tokens`: the connections of the person asking. `person`: their account name (`None` = the computer's owner, with no accounts).
/// `secrets`: also write those tokens. `library`: also write their favourites and collections. The settings kept by the
/// browser (language, history on/off…) are added by the web interface, which alone knows them.
pub fn build(
    global: &Config,
    own_tokens: &BTreeMap<String, String>,
    person: Option<&str>,
    is_admin: bool,
    secrets: bool,
    library: Option<&Library>,
) -> Value {
    let mut out = json!({
        "printsearch_settings": 2,
        "app_version": crate::update::current(),
        "exported_at": crate::log::timestamp(),
        "includes": { "tokens": secrets, "library": library.is_some() },
        "notes": [
            "No password is ever exported.",
            "The search history is not exported.",
            if secrets { "This file contains your connection tokens: keep it private." } else { "The connection tokens are not included." },
        ],
        "account": person.and_then(|p| global.account(p)).map(|a| json!({ "username": a.username, "role": a.role.key() })),
        "connected_sites": own_tokens.keys().collect::<Vec<_>>(),
    });
    if secrets {
        out["tokens"] = json!(own_tokens);
    }
    if is_admin {
        out["server"] = json!({
            "language": global.lang,
            "search_browser": global.browser.clone().unwrap_or_else(|| "auto".into()),
            "guide_completed": global.setup_done,
            "network": global.network,
            "accounts": global.accounts.iter().map(|a| json!({ "username": a.username, "role": a.role.key() })).collect::<Vec<_>>(),
        });
    }
    if let Some(l) = library {
        out["library"] = json!(l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Account, Network, Role};

    fn cfg() -> Config {
        let mut c = Config::default();
        c.tokens.insert("thingiverse".into(), "HOST-SECRET".into());
        c.browser = Some("chromium".into());
        c.lang = Some("fr".into());
        c.setup_done = true;
        c.network = Network {
            lan: true,
            guest_search: false,
            extra_hosts: vec!["box.lan".into()],
        };
        c.accounts.push(Account {
            username: "bob".into(),
            hash: "$argon2id$HASHVALUE".into(),
            role: Role::Admin,
            created: 1,
        });
        c.accounts.push(Account {
            username: "ann".into(),
            hash: "$argon2id$OTHERHASH".into(),
            role: Role::User,
            created: 2,
        });
        c
    }
    fn tokens() -> BTreeMap<String, String> {
        [
            ("thingiverse", "SECRET-TOKEN"),
            ("cults3d", "alice:SECRET-KEY"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into_iter()
        .collect()
    }

    #[test]
    fn nothing_secret_by_default() {
        let v = build(&cfg(), &tokens(), Some("bob"), true, false, None);
        let text = v.to_string();
        assert!(
            !text.contains("SECRET") && !text.contains("HASH") && !text.contains("argon2"),
            "{text}"
        );
        assert_eq!(v["connected_sites"], json!(["cults3d", "thingiverse"]));
        assert_eq!(v["account"], json!({ "username": "bob", "role": "admin" }));
        assert_eq!(v["includes"], json!({ "tokens": false, "library": false }));
        assert!(v.get("library").is_none() && v.get("tokens").is_none());
    }

    #[test]
    fn tokens_are_the_persons_own_and_only_when_asked() {
        let v = build(&cfg(), &tokens(), Some("ann"), false, true, None);
        assert_eq!(v["tokens"]["thingiverse"], "SECRET-TOKEN");
        assert!(
            !v.to_string().contains("HOST-SECRET") && !v.to_string().contains("HASH"),
            "never the computer's tokens nor a hash"
        );
        assert_eq!(v["includes"]["tokens"], true);
    }

    #[test]
    fn application_settings_for_administrators_only() {
        let admin = build(&cfg(), &tokens(), Some("bob"), true, false, None);
        assert_eq!(admin["server"]["search_browser"], "chromium");
        assert_eq!(admin["server"]["network"]["lan"], true);
        assert_eq!(
            admin["server"]["accounts"],
            json!([{ "username": "bob", "role": "admin" }, { "username": "ann", "role": "user" }])
        );
        let user = build(&cfg(), &tokens(), Some("ann"), false, false, None);
        assert!(
            user.get("server").is_none(),
            "a normal account learns nothing about the other accounts or the network setup"
        );
        assert!(!user.to_string().contains("bob"));
    }

    #[test]
    fn owner_without_accounts_and_library() {
        let v = build(
            &Config::default(),
            &BTreeMap::new(),
            None,
            true,
            false,
            Some(&Library::default()),
        );
        assert!(v["library"].is_object() && v["includes"]["library"] == true);
        assert!(v["account"].is_null());
        assert_eq!(v["server"]["search_browser"], "auto");
    }
}
