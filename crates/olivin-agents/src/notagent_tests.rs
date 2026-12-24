use super::*;

#[test]
fn resources_of_a_vault_are_never_trusted() {
    let options = StartOptions {
        program: "/bin/notagent-lite".into(),
        folder: "/vault".into(),
        data: std::env::temp_dir(),
        model: None,
        rights: Rights::AskFirst,
        resume: None,
    };
    assert!(args(&options).expect("arguments").contains(&"--no-trust".to_owned()));
}
