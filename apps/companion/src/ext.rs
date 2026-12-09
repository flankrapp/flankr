//! Device halves from other crates
//! (docs/design/20261208_02_PLUGIN_EXTENSION_POINTS_PLAN.md, decision 2).
//!
//! A crate that depends on this one registers a function with [`extend`]
//! and then starts the app with [`crate::run`] or
//! [`crate::android_run`]. [`crate::plugins::Plugins::builtin`] calls each
//! registered function, in order, after listing the built-in halves.
//! What a half needs to implement [`DevicePlugin`] is re-exported here.

use std::sync::Mutex;

pub use crate::plugins::{Build, DevicePlugin, PluginMessage, PluginOut, Screen, ViewKind};
pub use libcontrols::{DrawContext, PopupRow, Rect};
pub use libmsdf::drawlist::DrawList;

/// The device halves an extension adds, in its order.
#[derive(Default)]
pub struct Registry {
    halves: Vec<Box<dyn DevicePlugin>>,
}

impl Registry {
    /// Lists `half` after the built-in halves and any added before it.
    pub fn plugin(&mut self, half: Box<dyn DevicePlugin>) {
        self.halves.push(half);
    }

    pub(crate) fn into_halves(self) -> Vec<Box<dyn DevicePlugin>> {
        self.halves
    }
}

/// A function that adds device halves to a [`Registry`].
pub type Extension = fn(&mut Registry);

/// The functions [`extend`] registered, in their order.
static EXTRA: Mutex<Vec<Extension>> = Mutex::new(Vec::new());

/// Registers `add`, to be called whenever the app lists its device
/// halves. Called before the app starts.
pub fn extend(add: Extension) {
    EXTRA.lock().unwrap_or_else(|e| e.into_inner()).push(add);
}

/// The functions registered so far.
pub(crate) fn registered() -> Vec<Extension> {
    EXTRA.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// `builtin`, then the halves each of `extra` adds, in order. A half
/// whose namespace is already listed is left out and logged.
pub(crate) fn with_extensions(
    builtin: Vec<Box<dyn DevicePlugin>>,
    extra: &[Extension],
) -> Vec<Box<dyn DevicePlugin>> {
    let mut halves = builtin;
    for add in extra {
        let mut registry = Registry::default();
        add(&mut registry);
        for half in registry.into_halves() {
            if halves.iter().any(|h| h.ns() == half.ns()) {
                log::warn!("plugins: a second device half for {}; left out", half.ns());
            } else {
                halves.push(half);
            }
        }
    }
    halves
}
