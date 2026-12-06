//! Portable embedded-song timelines, native MIDI playback, and Web Audio.
#[cfg(all(feature = "audio", not(target_family = "wasm")))]
pub mod audio;
#[cfg(all(feature = "audio-ipc", not(target_family = "wasm")))]
mod audio_ipc;
#[cfg(all(feature = "web", target_family = "wasm"))]
pub mod browser;
#[cfg(feature = "native")]
mod native;
pub mod portable;
pub mod arrangement;
#[cfg(all(feature = "network", not(target_family = "wasm")))]
pub mod network;
#[cfg(feature = "native")]
use native::tui;
#[cfg(feature = "native")]
pub use native::*;

#[cfg(any(feature="network",feature="web-network"))]
mod session;
#[cfg(all(feature="network",not(target_family="wasm")))]
mod browser_gateway;
#[cfg(all(feature="web-network",target_family="wasm"))]
mod browser_session;
