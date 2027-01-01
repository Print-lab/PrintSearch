use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};

/// Saved settings: credentials per site ("thingiverse", "printables", "makerworld", "cults3d" as "user:key", "myminifactory")
/// and the browser used to read pages ("auto", an identifier or a path).
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Config {
    /// PrintSearch API keys (digests only), by account name; "" is the owner without account
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub api_keys: BTreeMap<String, crate::api::ApiKey>,
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub browser: Option<String>,
    /// Interface language ("en", "fr" or "de"), used for the tray icon menu
    #[serde(default)]
    pub lang: Option<String>,
    /// The first-start guide has been completed or skipped
    #[serde(default)]
    pub setup_done: bool,
    /// Single administrator kept by development builds between 0.3.5 and 0.4.0 (never released): moved into `accounts` when the file is loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin: Option<LegacyAdmin>,
    /// Accounts (see admin.rs). Only the Argon2id hash of each password is stored.
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub network: Network,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Manages the accounts, the network access and the application, from the computer running PrintSearch
    Admin,
    /// Own library, history and connections; no administration
    User,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::User => "user",
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Account {
    pub username: String,
    /// PHC string (`$argon2id$…`): algorithm, parameters, salt and hash
    pub hash: String,
    pub role: Role,
    #[serde(default)]
    pub created: u64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct LegacyAdmin {
    pub username: String,
    pub hash: String,
}

/// Access from the local network (see net.rs). Off by default: only this computer reaches the application.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct Network {
    /// Listen on the local network and not only on this computer
    #[serde(default)]
    pub lan: bool,
    /// Computers of the network may search without signing in (nothing else)
    #[serde(default)]
    pub guest_search: bool,
    /// More host names clients use to reach this computer (besides IP addresses, `.local` names and plain host names)
    #[serde(default)]
    pub extra_hosts: Vec<String>,
}

fn path() -> Result<PathBuf> {
    let dirs = ProjectDirs::from("dev", "printsearch", "printsearch").context("dossier de config introuvable")?;
    fs::create_dir_all(dirs.config_dir())?;
    Ok(dirs.config_dir().join("config.json"))
}

impl Config {
    pub fn token_for(&self, site: crate::providers::Site) -> Option<String> {
        use crate::providers::Site;
        let site = site.credentials(); // the laser sections of Cults/MakerWorld use the same connection
        self.tokens.get(site.key()).cloned().or_else(|| match site {
            Site::Thingiverse => std::env::var("THINGIVERSE_APP_TOKEN").ok(),
            _ => None,
        })
    }

    /// A single administrator (development builds, see `single administrator` above) becomes the first account.
    fn migrated(mut self) -> Self {
        if let Some(a) = self.admin.take() {
            if self.accounts.is_empty() {
                self.accounts.push(Account { username: a.username, hash: a.hash, role: Role::Admin, created: 0 });
            }
        }
        self
    }

    /// The account with this user name (names are not case-sensitive).
    pub fn account(&self, username: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.username.eq_ignore_ascii_case(username.trim()))
    }

    pub fn admin_count(&self) -> usize {
        self.accounts.iter().filter(|a| a.role == Role::Admin).count()
    }

    /// Loads the configuration. An unreadable or corrupted file is set aside (`config.json.bad`)
    /// and the application starts with an empty configuration instead of refusing to start.
    /// Replaces every stored secret found in `msg` by `***`. Error messages must never reveal a token or an API key,
    /// for example one that a library copied from a request address into its own error text.
    pub fn scrub(&self, msg: &str) -> String {
        let mut out = msg.to_string();
        let env = std::env::var("THINGIVERSE_APP_TOKEN").unwrap_or_default();
        for token in self.tokens.values().map(String::as_str).chain(std::iter::once(env.as_str())) {
            // the whole value, then its parts ("user:key" for Cults): each part is a secret too
            for secret in std::iter::once(token).chain(token.split(':')) {
                if secret.len() >= 4 {
                    out = out.replace(secret, "***");
                }
            }
        }
        out
    }

    pub fn load() -> Self {
        let Ok(p) = path() else { return Self::default() };
        if !p.exists() {
            return Self::default();
        }
        match fs::read_to_string(&p).map_err(anyhow::Error::from).and_then(|t| serde_json::from_str::<Self>(&t).map_err(anyhow::Error::from)) {
            Ok(c) => c.migrated(),
            Err(e) => {
                let bad = p.with_extension("json.bad");
                let _ = fs::rename(&p, &bad);
                crate::log::log_warn!("config.json unreadable ({e}); moved to {} and starting with defaults", bad.display());
                Self::default()
            }
        }
    }

    /// Atomic write (temporary file then rename): no half-written config.
    pub fn save(&self) -> Result<()> {
        let p = path()?;
        let tmp = p.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?; // tokens are secrets
        }
        fs::rename(&tmp, &p)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_hides_every_secret_and_its_parts() {
        let mut c = Config::default();
        c.tokens.insert("myminifactory".into(), "abcd1234".into());
        c.tokens.insert("cults3d".into(), "alice:KEYVALUE".into());
        c.tokens.insert("printables".into(), "xy".into()); // too short to be replaced safely
        let msg = "error sending request for url (https://x/api?q=a&key=abcd1234&page=1) user alice key KEYVALUE full alice:KEYVALUE xy";
        let out = c.scrub(msg);
        assert!(!out.contains("abcd1234") && !out.contains("KEYVALUE") && !out.contains("alice"), "{out}");
        assert!(out.contains("key=***&page=1") && out.ends_with(" xy"), "{out}");
        assert_eq!(Config::default().scrub("nothing to hide"), "nothing to hide");
    }
}
