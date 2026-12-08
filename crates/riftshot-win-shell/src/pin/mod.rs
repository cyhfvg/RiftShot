//! Always-on-top window that keeps a captured image pinned on the desktop.
//!
//! The module is split by responsibility: [`state`] owns the per-pin lifecycle and shared
//! constants, [`paint`] draws the capture, high-contrast border, drop shadow, opacity badge, and
//! folded capsule, [`interact`] routes wheel/key/gesture messages and the context menu, and
//! [`resize`] / [`titlebar`] implement move/resize and the hover titlebar.

pub mod interact;
mod markup;
mod menu;
pub mod paint;
pub mod resize;
pub mod state;
pub mod titlebar;
mod titlebar_input;
mod titlebar_paint;

pub use state::{
    active_pin_counts, close_all_pins, show_pin_window, unlock_all_click_through_pins,
};
