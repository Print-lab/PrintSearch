//! Accounts: user names and passwords, roles, login sessions and the brake on password guessing.
//!
//! The first account is created at the first start (see the guide in the web interface) and is an administrator.
//! Administrators can add accounts, normal ones or administrators; each account has its own favourites, collections,
//! search history, likes and connections to the sites (see profile.rs and library.rs).
//!
//! Passwords are stored as Argon2id hashes only. A login gives a random session token kept in memory (lost when the
//! application stops), sent as an `HttpOnly` cookie, and tied to the account: the role is read from the configuration at
//! every request, so removing an account or changing its role takes effect at once.
//!
//! What this protects against: another user of the same computer, or of the same network when network access is on.
//! It is not a replacement for the operating system's protection of your files: whoever can read `config.json` can
//! already use the tokens in it. Over the local network the connection is plain HTTP (no encryption): see the README.
//! Lost password: stop PrintSearch and run `printsearch admin reset`.
use crate::config::{Account, Role};
use anyhow::{anyhow, Result};
use argon2::{
    password_hash::{PasswordHash, SaltString},
    Argon2, PasswordHasher, PasswordVerifier,
};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const COOKIE: &str = "ps_admin";
const SESSION_MAX: Duration = Duration::from_secs(12 * 3600);
const SESSION_IDLE: Duration = Duration::from_secs(2 * 3600);
const MAX_SESSIONS: usize = 64;
/// Wrong passwords in a row before the first pause, for one account and for one network address
const FREE_TRIES_USER: u32 = 5;
const FREE_TRIES_IP: u32 = 15;

// ---------------------------------------------------------------------------------------------
// Account rules
// ---------------------------------------------------------------------------------------------

/// 3 to 32 characters: letters, digits, `.`, `_`, `-`; starts with a letter or a digit, does not end with a dot. The name
/// becomes a folder name, so the names Windows reserves for devices (`con`, `nul`, `com1`…) are refused too: on Windows a
/// trailing dot is dropped from a folder name, and `bob.` would be the same folder as `bob`.
pub fn check_username(u: &str) -> Result<(), String> {
    let ok = (3..=32).contains(&u.chars().count())
        && u.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && !u.ends_with('.')
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !ok {
        return Err("the user name must have 3 to 32 characters: letters, digits, \".\", \"_\" or \"-\", and not end with a dot".into());
    }
    let stem = u.split('.').next().unwrap_or(u).to_ascii_lowercase();
    let device = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if device {
        return Err("this user name is reserved by the system".into());
    }
    Ok(())
}

/// At least 8 characters, at most 128, not the user name, not one character repeated.
pub fn check_password(p: &str, username: &str) -> Result<(), String> {
    let n = p.chars().count();
    if n < 8 {
        return Err("the password must have at least 8 characters".into());
    }
    if n > 128 {
        return Err("the password is too long (at most 128 characters)".into());
    }
    if p.to_lowercase() == username.to_lowercase() {
        return Err("the password must differ from the user name".into());
    }
    let first = p.chars().next();
    if p.chars().all(|c| Some(c) == first) {
        return Err("the password is too simple".into());
    }
    Ok(())
}

pub fn hash_password(password: &str) -> Result<String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| anyhow!("no source of randomness: {e}"))?;
    let salt = SaltString::encode_b64(&salt).map_err(|e| anyhow!("{e}"))?;
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow!("{e}"))?
        .to_string())
}

fn password_matches(hash: &str, password: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    })
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn new_account(username: &str, password: &str, role: Role) -> Result<Account, String> {
    check_username(username)?;
    check_password(password, username)?;
    Ok(Account {
        username: username.to_string(),
        hash: hash_password(password).map_err(|e| e.to_string())?,
        role,
        created: now_secs(),
    })
}

// ---------------------------------------------------------------------------------------------
// Brake on password guessing: after a few wrong passwords the login is refused for a while, longer each time.
// One brake per account name (whoever tries it) and one per network address (whatever the name).
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Throttle {
    fails: u32,
    until: Option<Instant>,
    last: Instant,
}

impl Throttle {
    fn new(now: Instant) -> Self {
        Throttle {
            fails: 0,
            until: None,
            last: now,
        }
    }
    /// Seconds to wait before the next try, if any.
    fn wait(&self, now: Instant) -> Option<u64> {
        self.until
            .filter(|u| *u > now)
            .map(|u| (u - now).as_secs() + 1)
    }
    fn fail(&mut self, now: Instant, free: u32) {
        self.fails += 1;
        self.last = now;
        if self.fails >= free {
            let secs = (30u64 << (self.fails - free).min(5)).min(900);
            self.until = Some(now + Duration::from_secs(secs));
        }
    }
}

static BRAKE: LazyLock<Mutex<HashMap<String, Throttle>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn brake() -> std::sync::MutexGuard<'static, HashMap<String, Throttle>> {
    BRAKE.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoginError {
    /// Too many wrong passwords: seconds to wait
    Locked(u64),
    Bad,
}

/// Hash checked when the account does not exist, so that the time taken does not tell whether it does.
static DUMMY_HASH: LazyLock<String> =
    LazyLock::new(|| hash_password("no such account").unwrap_or_default());

/// Checks a password for an account (`None` = unknown user name). The password is always checked, even when the
/// account does not exist.
pub fn verify_account(
    account: Option<&Account>,
    username: &str,
    password: &str,
    ip: Option<IpAddr>,
) -> Result<(), LoginError> {
    verify_account_at(account, username, password, ip, Instant::now())
}

fn verify_account_at(
    account: Option<&Account>,
    username: &str,
    password: &str,
    ip: Option<IpAddr>,
    now: Instant,
) -> Result<(), LoginError> {
    let ukey = format!("u:{}", username.trim().to_lowercase());
    let ikey = ip.map(|i| format!("ip:{}", i.to_canonical()));
    {
        let b = brake();
        let wait = [Some(&ukey), ikey.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|k| b.get(k))
            .filter_map(|t| t.wait(now))
            .max();
        if let Some(s) = wait {
            return Err(LoginError::Locked(s));
        }
    }
    let ok = match account {
        Some(a) => password_matches(&a.hash, password),
        None => {
            let _ = password_matches(&DUMMY_HASH, password);
            false
        }
    };
    let mut b = brake();
    if ok {
        b.remove(&ukey);
        if let Some(k) = &ikey {
            b.remove(k);
        }
        Ok(())
    } else {
        b.entry(ukey)
            .or_insert_with(|| Throttle::new(now))
            .fail(now, FREE_TRIES_USER);
        if let Some(k) = ikey {
            b.entry(k)
                .or_insert_with(|| Throttle::new(now))
                .fail(now, FREE_TRIES_IP);
        }
        if b.len() > 1000 {
            b.retain(|_, t| {
                t.until.is_some_and(|u| u > now)
                    || now.duration_since(t.last) < Duration::from_secs(3600)
            });
        }
        Err(LoginError::Bad)
    }
}

// ---------------------------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------------------------

struct Session {
    token: String,
    user: String,
    created: Instant,
    seen: Instant,
}

static SESSIONS: Mutex<Vec<Session>> = Mutex::new(Vec::new());

fn sessions() -> std::sync::MutexGuard<'static, Vec<Session>> {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Comparison that does not stop at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

pub fn new_session(user: &str) -> Result<String> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| anyhow!("no source of randomness: {e}"))?;
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let now = Instant::now();
    let mut s = sessions();
    s.retain(|x| alive(x, now));
    if s.len() >= MAX_SESSIONS {
        s.remove(0); // the oldest one
    }
    s.push(Session {
        token: token.clone(),
        user: user.to_string(),
        created: now,
        seen: now,
    });
    Ok(token)
}

fn alive(s: &Session, now: Instant) -> bool {
    now.duration_since(s.created) < SESSION_MAX && now.duration_since(s.seen) < SESSION_IDLE
}

/// The account a session belongs to, if the session is still valid (an active session is kept alive).
pub fn session_user(token: Option<&str>) -> Option<String> {
    session_user_at(token, Instant::now())
}

fn session_user_at(token: Option<&str>, now: Instant) -> Option<String> {
    let token = token?;
    let mut s = sessions();
    s.retain(|x| alive(x, now));
    let x = s.iter_mut().find(|x| same(&x.token, token))?;
    x.seen = now;
    Some(x.user.clone())
}

pub fn end_session(token: &str) {
    sessions().retain(|x| !same(&x.token, token));
}

/// Every session of an account (account deleted, password reset by an administrator).
pub fn end_user_sessions(user: &str) {
    sessions().retain(|x| !x.user.eq_ignore_ascii_case(user));
}

/// After a password change: the other sessions of the account are closed, the current one stays.
pub fn end_other_sessions(user: &str, keep: &str) {
    sessions().retain(|x| !x.user.eq_ignore_ascii_case(user) || same(&x.token, keep));
}

// ---------------------------------------------------------------------------------------------
// Cookie
// ---------------------------------------------------------------------------------------------

pub fn token_from_cookies(header: &str) -> Option<&str> {
    header
        .split(';')
        .filter_map(|p| p.trim().strip_prefix(COOKIE)?.strip_prefix('='))
        .next()
        .filter(|t| !t.is_empty())
}

/// `SameSite=Lax`, not `Strict`: the return from Thingiverse's authorisation page is a navigation coming from another
/// site and must still carry the cookie.
pub fn set_cookie(token: &str) -> String {
    format!(
        "{COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={}",
        SESSION_MAX.as_secs()
    )
}

pub fn clear_cookie() -> String {
    format!("{COOKIE}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sessions and the brake are globals: the tests that use them take turns.
    static SERIAL: Mutex<()> = Mutex::new(());
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn user_names_are_checked() {
        for ok in ["bob", "Alice.B-2", "a_b", &"x".repeat(32)] {
            assert!(check_username(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "ab",
            "-bob",
            ".bob",
            "bob smith",
            "bob@home",
            "é-é-é",
            &"x".repeat(33),
            "bob\n",
            "bob.",
            "bob..",
            "con",
            "NUL",
            "aux.txt",
            "com1",
            "LPT9",
            "prn",
        ] {
            assert!(check_username(bad).is_err(), "{bad:?}");
        }
        for ok in ["com0", "com10", "lpt", "console", "nullable", "a.b"] {
            assert!(check_username(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn passwords_are_checked() {
        assert!(check_password("correct horse", "bob").is_ok());
        assert!(check_password("short", "bob").is_err());
        assert!(
            check_password("aaaaaaaaaa", "bob").is_err(),
            "one character repeated"
        );
        assert!(
            check_password("BOBBOBBOB", "bobbobbob").is_err(),
            "same as the user name, whatever the case"
        );
        assert!(check_password(&"é".repeat(129), "bob").is_err());
        assert!(
            check_password(&format!("{}{}", "é".repeat(64), "ab".repeat(32)), "bob").is_ok(),
            "128 characters, though more than 128 bytes"
        );
    }

    #[test]
    fn hash_is_salted_and_verifies() {
        let a = hash_password("correct horse").unwrap();
        let b = hash_password("correct horse").unwrap();
        assert!(
            a.starts_with("$argon2id$") && a != b,
            "a new salt each time"
        );
        assert!(!a.contains("correct horse"));
        assert!(password_matches(&a, "correct horse"));
        assert!(!password_matches(&a, "correct horsE"));
        assert!(!password_matches("not a hash", "correct horse"));
        assert!(
            new_account("bob", "short", Role::User).is_err()
                && new_account("b", "correct horse", Role::User).is_err()
        );
        let acc = new_account("bob", "correct horse", Role::Admin).unwrap();
        assert_eq!((acc.username.as_str(), acc.role), ("bob", Role::Admin));
    }

    #[test]
    fn throttle_pauses_then_lengthens() {
        let t0 = Instant::now();
        let mut t = Throttle::new(t0);
        for _ in 0..FREE_TRIES_USER - 1 {
            t.fail(t0, FREE_TRIES_USER);
            assert!(t.wait(t0).is_none(), "free tries");
        }
        t.fail(t0, FREE_TRIES_USER);
        assert_eq!(t.wait(t0), Some(31));
        assert!(t.wait(t0 + Duration::from_secs(31)).is_none());
        t.fail(t0, FREE_TRIES_USER);
        assert_eq!(t.wait(t0), Some(61), "doubles");
        for _ in 0..20 {
            t.fail(t0, FREE_TRIES_USER);
        }
        assert_eq!(t.wait(t0), Some(901), "capped at 15 minutes");
    }

    #[test]
    fn login_brake_is_per_account_and_per_address() {
        let _g = serial();
        brake().clear();
        let ann = new_account("ann.brake", "correct horse", Role::User).unwrap();
        let bob = new_account("bob.brake", "another pass", Role::User).unwrap();
        let ip1: IpAddr = "192.0.2.10".parse().unwrap();
        let ip2: IpAddr = "192.0.2.11".parse().unwrap();
        let t0 = Instant::now();
        let try_ = |a: &Account, pw: &str, ip, at| {
            verify_account_at(Some(a), &a.username, pw, Some(ip), at)
        };
        for _ in 0..FREE_TRIES_USER {
            assert_eq!(try_(&ann, "wrong wrong", ip1, t0), Err(LoginError::Bad));
        }
        assert!(
            matches!(
                try_(&ann, "correct horse", ip2, t0),
                Err(LoginError::Locked(_))
            ),
            "ann is paused, from any address"
        );
        assert!(
            try_(&bob, "another pass", ip2, t0).is_ok(),
            "bob is not affected by ann's failures"
        );
        assert!(
            try_(&ann, "correct horse", ip2, t0 + Duration::from_secs(31)).is_ok(),
            "after the pause"
        );
        // an unknown name is braked too, and does not reveal that it is unknown
        for _ in 0..FREE_TRIES_USER {
            assert_eq!(
                verify_account_at(None, "ghost", "whatever pw", Some(ip2), t0),
                Err(LoginError::Bad)
            );
        }
        assert!(matches!(
            verify_account_at(None, "ghost", "whatever pw", Some(ip2), t0),
            Err(LoginError::Locked(_))
        ));
        // one address trying many names is paused after FREE_TRIES_IP failures
        brake().clear();
        for i in 0..FREE_TRIES_IP {
            assert_eq!(
                verify_account_at(None, &format!("name{i}"), "whatever pw", Some(ip1), t0),
                Err(LoginError::Bad)
            );
        }
        assert!(
            matches!(
                try_(&bob, "another pass", ip1, t0),
                Err(LoginError::Locked(_))
            ),
            "the address is paused whatever the name"
        );
        brake().clear();
    }

    #[test]
    fn sessions_belong_to_an_account_and_expire() {
        let _g = serial();
        let tok = new_session("Bob").unwrap();
        assert_eq!(tok.len(), 64);
        let t0 = Instant::now();
        assert_eq!(session_user_at(Some(&tok), t0).as_deref(), Some("Bob"));
        assert!(session_user_at(Some("nope"), t0).is_none() && session_user_at(None, t0).is_none());
        // activity keeps it alive past the idle delay, up to the absolute limit
        assert!(session_user_at(Some(&tok), t0 + Duration::from_secs(3600)).is_some());
        assert!(session_user_at(Some(&tok), t0 + Duration::from_secs(2 * 3600 + 1800)).is_some());
        assert!(
            session_user_at(
                Some(&tok),
                t0 + Duration::from_secs(2 * 3600 + 1800 + 2 * 3600 + 1)
            )
            .is_none(),
            "idle too long"
        );
    }

    #[test]
    fn sessions_can_be_ended_by_account() {
        let _g = serial();
        let (a1, a2, b1) = (
            new_session("ann").unwrap(),
            new_session("Ann").unwrap(),
            new_session("bob").unwrap(),
        );
        end_other_sessions("ann", &a1);
        assert!(
            session_user(Some(&a1)).is_some()
                && session_user(Some(&a2)).is_none()
                && session_user(Some(&b1)).is_some(),
            "only ann's other sessions"
        );
        end_user_sessions("ANN");
        assert!(session_user(Some(&a1)).is_none() && session_user(Some(&b1)).is_some());
        end_session(&b1);
        assert!(session_user(Some(&b1)).is_none());
    }

    #[test]
    fn at_most_64_sessions() {
        let _g = serial();
        let first = new_session("x.first").unwrap();
        for _ in 0..MAX_SESSIONS + 2 {
            new_session("x.other").unwrap();
        }
        assert!(
            session_user(Some(&first)).is_none(),
            "the oldest is dropped"
        );
        assert!(sessions().len() <= MAX_SESSIONS);
        end_user_sessions("x.other");
    }

    #[test]
    fn cookie_parsing() {
        assert_eq!(
            token_from_cookies("a=1; ps_admin=abc123; b=2"),
            Some("abc123")
        );
        assert_eq!(token_from_cookies("ps_admin=abc"), Some("abc"));
        assert_eq!(token_from_cookies("ps_admin="), None);
        assert_eq!(token_from_cookies("xps_admin=abc; other=1"), None);
        assert_eq!(token_from_cookies(""), None);
        assert!(set_cookie("t").contains("HttpOnly") && set_cookie("t").contains("SameSite=Lax"));
        assert!(clear_cookie().contains("Max-Age=0"));
    }
}
