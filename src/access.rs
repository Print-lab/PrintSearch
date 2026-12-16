//! Who may do what: every route belongs to one access level, and the level is checked against who is asking
//! (nobody, the computer's owner when there are no accounts, or an account) and where from (this computer or
//! another one on the network).
//!
//! Administration (accounts, network access, search browser, console, logs) is reserved to administrators **using the
//! computer that runs PrintSearch**: the network connection is plain HTTP, and nothing that changes the setup should
//! travel over it.
use crate::config::Role;
use axum::http::Method;

#[derive(Clone, Debug, PartialEq)]
pub enum Identity {
    /// Not signed in
    Guest,
    /// No accounts exist yet and the request comes from this computer: the owner, as before accounts existed
    Owner,
    Account {
        username: String,
        role: Role,
    },
}

impl Identity {
    pub fn is_admin(&self) -> bool {
        matches!(
            self,
            Identity::Owner
                | Identity::Account {
                    role: Role::Admin,
                    ..
                }
        )
    }
    pub fn username(&self) -> Option<&str> {
        match self {
            Identity::Account { username, .. } => Some(username),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The page, icons, version, sign-in and sign-out: anyone who can reach the server
    Open,
    /// Like `Open`, but from this computer only (quit, creating the first account, OAuth return)
    LocalOpen,
    /// Searching: signed-in people, and guests when allowed
    Search,
    /// Own library, history, likes, connections, password: signed-in people
    Personal,
    /// Like `Personal`, from this computer only (the OAuth login with Thingiverse returns to localhost)
    PersonalLocal,
    /// Administrators, from this computer
    Admin,
}

/// Anything not listed is administration: a new route is closed until it is classified.
pub fn classify(_method: &Method, path: &str) -> Access {
    match path {
        "/" | "/api/status" | "/api/update" | "/api/admin/session" | "/api/admin/login"
        | "/api/admin/logout" | "/api/lang" => Access::Open,
        p if p.starts_with("/icons/") => Access::Open,
        "/api/quit" | "/api/admin/create" | "/api/admin/setup-done" | "/callback" => {
            Access::LocalOpen
        }
        "/api/search" => Access::Search,
        "/api/library"
        | "/api/library/export"
        | "/api/like"
        | "/api/collect"
        | "/api/login"
        | "/api/logout"
        | "/api/profile"
        | "/api/history"
        | "/api/admin/password"
        | "/api/settings/export" => Access::Personal,
        "/auth/thingiverse" => Access::PersonalLocal,
        _ => Access::Admin,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Denied {
    /// Sign in first (401)
    LoginRequired,
    /// Signed in, but not an administrator (403)
    AdminRequired,
    /// Only from the computer running PrintSearch (403)
    LocalOnly,
}

/// `accounts`: at least one account exists. `guest_search`: guests of the network may search.
pub fn decide(
    access: Access,
    who: &Identity,
    local: bool,
    accounts: bool,
    guest_search: bool,
) -> Result<(), Denied> {
    let needs_local = matches!(
        access,
        Access::LocalOpen | Access::PersonalLocal | Access::Admin
    );
    if needs_local && !local {
        return Err(Denied::LocalOnly);
    }
    match access {
        Access::Open | Access::LocalOpen => Ok(()),
        Access::Search => match who {
            Identity::Guest if !local && !guest_search => Err(Denied::LoginRequired),
            _ => Ok(()),
        },
        Access::Personal | Access::PersonalLocal => match who {
            Identity::Guest if accounts => Err(Denied::LoginRequired),
            Identity::Guest => Err(Denied::LocalOnly), // a computer of the network, and nobody can sign in: nothing personal to reach
            _ => Ok(()),
        },
        Access::Admin => match who {
            Identity::Guest if accounts => Err(Denied::LoginRequired),
            Identity::Guest => Err(Denied::LocalOnly),
            Identity::Account {
                role: Role::User, ..
            } => Err(Denied::AdminRequired),
            _ => Ok(()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user() -> Identity {
        Identity::Account {
            username: "ann".into(),
            role: Role::User,
        }
    }
    fn admin() -> Identity {
        Identity::Account {
            username: "bob".into(),
            role: Role::Admin,
        }
    }

    #[test]
    fn every_route_of_the_interface_is_classified() {
        use Access::*;
        let g = Method::GET;
        let p = Method::POST;
        for (m, path, want) in [
            (&g, "/", Open),
            (&g, "/icons/thangs.svg", Open),
            (&g, "/api/status", Open),
            (&g, "/api/update", Open),
            (&p, "/api/lang", Open),
            (&g, "/api/admin/session", Open),
            (&p, "/api/admin/login", Open),
            (&p, "/api/admin/logout", Open),
            (&p, "/api/quit", LocalOpen),
            (&p, "/api/admin/create", LocalOpen),
            (&p, "/api/admin/setup-done", LocalOpen),
            (&g, "/callback", LocalOpen),
            (&g, "/api/search", Search),
            (&g, "/api/library", Personal),
            (&p, "/api/library", Personal),
            (&g, "/api/library/export", Personal),
            (&p, "/api/like", Personal),
            (&p, "/api/collect", Personal),
            (&p, "/api/login", Personal),
            (&p, "/api/logout", Personal),
            (&g, "/api/profile", Personal),
            (&p, "/api/history", Personal),
            (&p, "/api/admin/password", Personal),
            (&p, "/api/settings/export", Personal),
            (&g, "/auth/thingiverse", PersonalLocal),
            (&g, "/api/browser", Admin),
            (&p, "/api/browser", Admin),
            (&p, "/api/command", Admin),
            (&g, "/api/logs", Admin),
            (&g, "/api/logs/export", Admin),
            (&g, "/api/accounts", Admin),
            (&p, "/api/accounts", Admin),
            (&p, "/api/accounts/delete", Admin),
            (&p, "/api/accounts/role", Admin),
            (&p, "/api/accounts/password", Admin),
            (&g, "/api/network", Admin),
            (&p, "/api/network", Admin),
            (&g, "/api/unknown-new-route", Admin),
            (&g, "/api/search/../quit", Admin),
        ] {
            assert_eq!(classify(m, path), want, "{m} {path}");
        }
    }

    #[test]
    fn single_user_mode_is_as_before() {
        // no accounts: this computer's owner can do everything, other computers can only search
        for a in [
            Access::Open,
            Access::LocalOpen,
            Access::Search,
            Access::Personal,
            Access::PersonalLocal,
            Access::Admin,
        ] {
            assert_eq!(
                decide(a, &Identity::Owner, true, false, false),
                Ok(()),
                "{a:?}"
            );
        }
        assert_eq!(
            decide(Access::Search, &Identity::Guest, false, false, true),
            Ok(()),
            "a network without accounts, guest search on"
        );
        assert_eq!(
            decide(Access::Admin, &Identity::Guest, false, false, true),
            Err(Denied::LocalOnly)
        );
    }

    #[test]
    fn guests_of_the_network() {
        let g = Identity::Guest;
        assert_eq!(decide(Access::Open, &g, false, true, false), Ok(()));
        assert_eq!(
            decide(Access::Search, &g, false, true, false),
            Err(Denied::LoginRequired),
            "no guest search by default"
        );
        assert_eq!(
            decide(Access::Search, &g, false, true, true),
            Ok(()),
            "unless allowed"
        );
        assert_eq!(
            decide(Access::Personal, &g, false, true, true),
            Err(Denied::LoginRequired)
        );
        assert_eq!(
            decide(Access::Admin, &g, false, true, true),
            Err(Denied::LocalOnly)
        );
        assert_eq!(
            decide(Access::LocalOpen, &g, false, true, true),
            Err(Denied::LocalOnly)
        );
        // network without any account (PRINTSEARCH_BIND): searching is open as before, nothing personal
        assert_eq!(
            decide(Access::Search, &g, false, false, false),
            Err(Denied::LoginRequired),
            "only when guest search is on"
        );
        assert_eq!(
            decide(Access::Personal, &g, false, false, false),
            Err(Denied::LocalOnly)
        );
    }

    #[test]
    fn guests_at_the_computer_when_accounts_exist() {
        let g = Identity::Guest;
        assert_eq!(
            decide(Access::Search, &g, true, true, false),
            Ok(()),
            "searching stays open at the computer"
        );
        assert_eq!(
            decide(Access::Personal, &g, true, true, false),
            Err(Denied::LoginRequired)
        );
        assert_eq!(
            decide(Access::Admin, &g, true, true, false),
            Err(Denied::LoginRequired)
        );
        assert_eq!(decide(Access::LocalOpen, &g, true, true, false), Ok(()));
    }

    #[test]
    fn normal_accounts_and_administrators() {
        for local in [true, false] {
            for a in [Access::Open, Access::Search, Access::Personal] {
                assert_eq!(
                    decide(a, &user(), local, true, false),
                    Ok(()),
                    "{a:?} local={local}"
                );
                assert_eq!(decide(a, &admin(), local, true, false), Ok(()));
            }
        }
        assert_eq!(
            decide(Access::Admin, &user(), true, true, false),
            Err(Denied::AdminRequired)
        );
        assert_eq!(
            decide(Access::Admin, &user(), false, true, false),
            Err(Denied::LocalOnly),
            "from the network, even the reason stays vague"
        );
        assert_eq!(decide(Access::Admin, &admin(), true, true, false), Ok(()));
        assert_eq!(
            decide(Access::Admin, &admin(), false, true, false),
            Err(Denied::LocalOnly),
            "administration never travels over the network"
        );
        assert_eq!(
            decide(Access::PersonalLocal, &user(), false, true, false),
            Err(Denied::LocalOnly)
        );
        assert_eq!(
            decide(Access::PersonalLocal, &user(), true, true, false),
            Ok(())
        );
    }

    #[test]
    fn identity_helpers() {
        assert!(
            Identity::Owner.is_admin()
                && admin().is_admin()
                && !user().is_admin()
                && !Identity::Guest.is_admin()
        );
        assert_eq!(user().username(), Some("ann"));
        assert!(Identity::Owner.username().is_none());
    }
}
