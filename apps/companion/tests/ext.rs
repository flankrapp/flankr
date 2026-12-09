//! A crate that depends on the app registers a device half with
//! `companion::ext::extend`, and the app lists it after the built-in ones
//! (docs/design/20261208_02_PLUGIN_EXTENSION_POINTS_PLAN.md, step 2). In
//! a test binary of its own, so the registration reaches no other test.

#![cfg(not(target_os = "android"))]

use companion::ext::{
    DevicePlugin, DrawContext, DrawList, PluginMessage, PluginOut, Rect, Registry, ViewKind,
};
use companion::plugins::{Availability, Plugins};
use libflankr_proto::companion::PluginInfo;

struct Extra {
    ns: &'static str,
    supports: &'static str,
}

impl DevicePlugin for Extra {
    fn ns(&self) -> &'static str {
        self.ns
    }
    fn supports(&self) -> &'static str {
        self.supports
    }
    fn action(&mut self, _: &str, _: &mut PluginOut) {}
    fn message(&mut self, _: PluginMessage, _: &mut PluginOut) {}
    fn height(&self, _: &ViewKind, _: f32, _: f32) -> f32 {
        0.0
    }
    fn draw(&self, _: &ViewKind, _: Rect, _: f32, _: &DrawContext, _: &mut DrawList) {}
    fn tap(&mut self, _: &ViewKind, _: f32, _: f32, _: &mut PluginOut) {}
    fn close(&mut self, _: &ViewKind) {}
}

fn extra(r: &mut Registry) {
    r.plugin(Box::new(Extra {
        ns: "dev.flankr.plugins.extra",
        supports: "0.1",
    }));
}

/// A second half for Planning, which only a newer daemon could use: were
/// it listed, Planning at 0.1.0 would need a newer flankr.
fn clash(r: &mut Registry) {
    r.plugin(Box::new(Extra {
        ns: "dev.flankr.plugins.planning",
        supports: "9.9",
    }));
}

fn info(ns: &str) -> PluginInfo {
    PluginInfo {
        ns: ns.into(),
        name: String::new(),
        description: String::new(),
        version: "0.1.0".into(),
        enabled: true,
        menu: Vec::new(),
        reason: None,
    }
}

#[test]
fn an_extension_is_listed_after_the_builtin_halves_and_a_second_half_is_left_out() {
    companion::ext::extend(extra);
    companion::ext::extend(clash);
    let mut plugins = Plugins::builtin();
    plugins.set_infos(vec![
        info("dev.flankr.plugins.planning"),
        info("dev.flankr.plugins.extra"),
        info("dev.flankr.plugins.other"),
    ]);
    assert_eq!(
        plugins.availability("dev.flankr.plugins.extra"),
        Availability::Usable
    );
    assert_eq!(
        plugins.availability("dev.flankr.plugins.planning"),
        Availability::Usable
    );
    assert_eq!(
        plugins.availability("dev.flankr.plugins.other"),
        Availability::NeedsNewerApp
    );
}
