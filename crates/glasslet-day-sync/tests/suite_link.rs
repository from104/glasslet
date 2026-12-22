//! An older Day Google sign-in moves to the Suite account of its address,
//! and a Day account whose Suite account was removed goes too
//! (docs/GOOGLE-ACCOUNTS-DESIGN.md §4.2, §5). Its own test binary: it
//! points the keychain at a scratch folder for the whole process.

use glasslet_day_core::store::{Roots, Store};
use glasslet_day_sync::http::{NetError, Resp, Transport};
use glasslet_day_sync::{Account, Accounts, Kind, service};
use glasslet_drive::account::{Config, Paths};

const DAY: &str = "glasslet-day";

/// Google: a token, the primary calendar, no calendars.
struct Fake;

impl Transport for Fake {
    fn send(
        &self,
        _m: &str,
        url: &str,
        _h: &[(String, String)],
        _b: Option<&str>,
    ) -> Result<Resp, NetError> {
        let body = if url.contains("oauth2.googleapis.com/token") {
            r#"{"access_token":"acc","expires_in":3600}"#
        } else if url.contains("/calendars/primary") {
            r#"{"id":"Me@Example.com"}"#
        } else {
            r#"{"items":[]}"#
        };
        Ok(Resp {
            status: 200,
            headers: std::collections::BTreeMap::default(),
            body: body.into(),
        })
    }
}

#[test]
fn an_older_sign_in_joins_its_suite_account_and_leaves_with_it() {
    let base =
        std::env::temp_dir().join(format!("glasslet-day-link-{}", glasslet_shell::id::new()));
    // Never the real keychain.
    unsafe { std::env::set_var("GLASSLET_SECRETS_DIR", base.join("secrets")) };
    let (config_day, state_day) = (base.join("config/day"), base.join("state/day"));
    std::fs::create_dir_all(&config_day).unwrap();
    std::fs::write(base.join("config/google-client.json"), r#"{"installed":{"client_id":"x.apps.googleusercontent.com","client_secret":"s","auth_uri":"https://accounts.google.com/o/oauth2/auth","token_uri":"https://oauth2.googleapis.com/token"}}"#).unwrap();
    let old = Account {
        id: "google-old".into(),
        kind: Kind::Google,
        name: "Google".into(),
        url: String::new(),
        user: String::new(),
        calendars: vec![],
        on: true,
        ignored: vec![],
        email: String::new(),
        suite: String::new(),
    };
    Accounts { list: vec![old] }.save(&config_day).unwrap();
    glasslet_shell::secrets::set(DAY, "google-old", "refresh-1").unwrap();
    let mut store = Store::load(Roots::under(&base.join("data")));

    let out = service::sync_with(&Fake, &mut store, &config_day, &state_day, None, 0);
    assert!(out[0].1.errors.is_empty(), "{out:?}");
    let acc = Accounts::load(&config_day).list.remove(0);
    assert_eq!(acc.email, "me@example.com");
    assert_eq!(acc.name, "me@example.com");
    let suite = Paths {
        config_root: base.join("config"),
        state_root: base.join("state"),
    };
    let c = Config::load(&suite);
    let a = c
        .account(&acc.suite)
        .expect("a Suite account for the address");
    assert_eq!(a.email, "me@example.com");
    assert!(a.has("https://www.googleapis.com/auth/calendar.events"));
    assert!(
        c.drive.is_empty(),
        "a moved Day sign-in is not the Drive account"
    );
    // The token moved: the older entry is gone, the Suite key has it.
    assert_eq!(
        glasslet_shell::secrets::get(DAY, "google-old").unwrap(),
        None
    );
    let key = &a.keys[0].k;
    assert_eq!(
        glasslet_shell::secrets::get("glasslet", key)
            .unwrap()
            .as_deref(),
        Some("refresh-1")
    );

    // Syncing again signs in with the Suite key.
    let out = service::sync_with(&Fake, &mut store, &config_day, &state_day, None, 0);
    assert!(out[0].1.errors.is_empty(), "{out:?}");

    // It becomes the Drive account and Drive sync is signed out: the
    // calendars still sync with it.
    Config::update(&suite, |c| {
        c.drive = acc.suite.clone();
        c.google = true;
    })
    .unwrap();
    glasslet_drive::account::sign_out(&suite, &|_| {}).unwrap();
    let c = Config::load(&suite);
    assert!(
        c.drive.is_empty() && c.account(&acc.suite).is_some(),
        "only Drive sync stopped"
    );
    let out = service::sync_with(&Fake, &mut store, &config_day, &state_day, None, 0);
    assert!(out[0].1.errors.is_empty(), "{out:?}");

    // An older Glasslet rewrote sync.json without the list: nothing is pruned.
    let kept = std::fs::read_to_string(base.join("config/sync.json")).unwrap();
    std::fs::write(
        base.join("config/sync.json"),
        r#"{"google":false,"memos":true}"#,
    )
    .unwrap();
    let _ = service::sync_with(&Fake, &mut store, &config_day, &state_day, None, 0);
    assert_eq!(Accounts::load(&config_day).list.len(), 1);
    std::fs::write(base.join("config/sync.json"), kept).unwrap();

    // The Suite account removed (Settings): the Day account goes with it.
    Config::update(&suite, |c| c.accounts.clear()).unwrap();
    let out = service::sync_with(&Fake, &mut store, &config_day, &state_day, None, 0);
    assert_eq!(
        out,
        [] as [(std::string::String, glasslet_day_sync::Report); 0]
    );
    assert_eq!(
        Accounts::load(&config_day).list,
        [] as [glasslet_day_sync::Account; 0]
    );
    let _ = std::fs::remove_dir_all(base);
}
