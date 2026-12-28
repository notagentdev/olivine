use std::fs;

use tempfile::tempdir;

use crate::{Agents, Otherwise, Profile, new_token};

#[test]
fn starter_profile_does_not_grant_download_visibility() {
    let agents = Agents::starter().unwrap();
    let profile = agents.profiles.first().unwrap();
    assert_eq!(profile.decide("web.downloads", Some("https://example.com/a")), crate::Decision::Deny);
    assert_eq!(profile.decide("web.snapshot", Some("https://example.com/a")), crate::Decision::Ask);
}

#[test]
fn missing_and_broken_files_return_disabled_empty_agents() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("does-not-exist.json");
    assert_eq!(Agents::load_from(&missing), Agents::default());

    let broken = dir.path().join("broken.json");
    fs::write(&broken, "{not valid json").unwrap();
    assert_eq!(Agents::load_from(&broken), Agents::default());
}

#[test]
fn save_and_load_round_trip_and_mode_0600() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("nested").join("agents.json");

    let agents = Agents {
        enabled: true,
        profiles: vec![
            Profile {
                name: "reader".to_string(),
                token: new_token().unwrap(),
                allow: vec!["@read".to_string()],
                ask: vec!["files.write(Inbox/**)".to_string()],
                deny: vec!["files.*(Private/**)".to_string()],
                otherwise: Otherwise::Deny,
            },
            // Profiles with problems are preserved as written on save/load.
            Profile {
                name: String::new(),
                token: "too-short".to_string(),
                allow: vec!["not.a.method".to_string()],
                ask: Vec::new(),
                deny: Vec::new(),
                otherwise: Otherwise::Ask,
            },
        ],
    };

    agents.save_to(&file).unwrap();
    assert_eq!(Agents::load_from(&file), agents);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn profile_of_skips_broken_profiles_and_takes_first_valid_duplicate() {
    let token = new_token().unwrap();
    let agents = Agents {
        enabled: true,
        profiles: vec![
            Profile {
                name: "broken".to_string(),
                token: token.clone(),
                allow: vec!["bogus.*".to_string()],
                ask: Vec::new(),
                deny: Vec::new(),
                otherwise: Otherwise::Deny,
            },
            Profile {
                name: "first-valid".to_string(),
                token: token.clone(),
                allow: vec!["@read".to_string()],
                ask: Vec::new(),
                deny: Vec::new(),
                otherwise: Otherwise::Deny,
            },
            Profile {
                name: "second-valid".to_string(),
                token: token.clone(),
                allow: vec!["*".to_string()],
                ask: Vec::new(),
                deny: Vec::new(),
                otherwise: Otherwise::Ask,
            },
        ],
    };

    let found = agents.profile_of(&token).expect("must find first valid profile");
    assert_eq!(found.name, "first-valid");
    assert!(agents.profile_of("wrong-token").is_none());
}

#[test]
fn starter_and_new_token_properties() {
    let starter = Agents::starter().unwrap();
    assert!(starter.enabled);
    assert_eq!(starter.profiles.len(), 1);
    let profile = &starter.profiles[0];
    assert_eq!(profile.name, "default");
    assert_eq!(profile.allow, vec!["@read"]);
    assert!(profile.ask.is_empty());
    assert!(profile.deny.is_empty());
    assert_eq!(profile.otherwise, Otherwise::Ask);
    assert!(profile.problem().is_none());

    let a = new_token().unwrap();
    let b = new_token().unwrap();
    assert_ne!(a, b);
    assert_eq!(a.len(), 64);
    assert_eq!(b.len(), 64);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(b.chars().all(|c| c.is_ascii_hexdigit()));
}
