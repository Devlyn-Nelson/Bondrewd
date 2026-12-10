//! Re-exports `bondrewd` from a module, like a protocol library would, so that
//! `bondrewd-reexport-user` can derive without depending on `bondrewd` itself.

pub mod protocol {
    pub use bondrewd;
}
