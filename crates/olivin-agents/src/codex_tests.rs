use super::*;

#[test]
fn it_starts_the_app_server() {
    assert_eq!(args(), ["app-server"]);
}
