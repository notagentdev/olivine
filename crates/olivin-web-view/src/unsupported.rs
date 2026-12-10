use gpui::{Context, Window};

use crate::{Native, WebView};

pub(crate) fn build(_address: &str, _window: &Window, _cx: &mut Context<WebView>) -> Result<Native, String> {
    Err(if cfg!(target_os = "linux") {
        "The native web view needs an Xlib window; gpui uses XCB or Wayland on Linux."
    } else {
        "The native web view is not supported on this system."
    }
    .to_owned())
}
