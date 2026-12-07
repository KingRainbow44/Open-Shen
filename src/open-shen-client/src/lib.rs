//! The patch DLL the 7.2 client loads as `Astrolabe.dll`, whose pure parts build and test anywhere.

pub mod config;
pub mod deadline;
pub mod keys;
pub mod pattern;
pub mod pe;
pub mod proxy;
pub mod redirect;
pub mod scan;
pub mod sites;
pub mod syscall;

#[cfg(windows)]
mod win;
