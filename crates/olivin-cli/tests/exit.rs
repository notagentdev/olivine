use std::process::Command;

#[test]
fn exit_codes_distinguish_help_wrong_usage_and_input_errors() {
    let dir = tempfile::tempdir().unwrap();
    for (args, code, message) in [
        (vec!["--help"], 0, "olivin-cli"),
        (vec!["--profile", "test"], 2, "olivin-cli"),
        (vec!["files.read", "path"], 2, "needs a value"),
        (vec!["files.patch", "path=a.md", "old=@missing", "new=b"], 1, "io"),
    ] {
        let output =
            Command::new(env!("CARGO_BIN_EXE_olivin-cli")).current_dir(dir.path()).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        let bytes = if code == 0 { output.stdout } else { output.stderr };
        assert!(String::from_utf8(bytes).unwrap().contains(message));
    }
}
