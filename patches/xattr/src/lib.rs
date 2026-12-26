//! The one function of xattr 0.2 that zed-async-tar calls, from xattr 1.

#[cfg(unix)]
pub use xattr1::set;
