pub mod autostart;
pub mod geometry;
pub mod opener;
pub mod secrets;
pub mod terminal;
pub mod traits;
#[cfg(windows)]
pub mod windows;
#[cfg(not(windows))]
#[path = "windows/stub.rs"]
pub mod windows;
