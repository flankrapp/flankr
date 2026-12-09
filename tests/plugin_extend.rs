//! A crate that depends on flankr registers a plugin with
//! `registry::extend`, and the daemon lists it after the built-in ones
//! (docs/design/20261208_02_PLUGIN_EXTENSION_POINTS_PLAN.md, step 1).
//! In a test binary of its own, so the registration reaches no other test.

use std::sync::Arc;

use flankr::plugins::registry;
use flankr::plugins::{CommandSpec, MenuItem, Plugin, PluginCtx, PluginError, PluginVersion};

struct Extra(&'static str);

#[async_trait::async_trait]
impl Plugin for Extra {
    fn ns(&self) -> &'static str {
        self.0
    }
    fn name(&self) -> &'static str {
        "Extra"
    }
    fn description(&self) -> &'static str {
        "A plugin from another crate."
    }
    fn version(&self) -> PluginVersion {
        PluginVersion::Semver("0.1.0")
    }
    fn menu(&self) -> &'static [MenuItem] {
        &[]
    }
    fn read_patterns(&self) -> &'static [&'static str] {
        &[]
    }
    fn commands(&self) -> &'static [CommandSpec] {
        &[]
    }
    async fn call(
        &self,
        method: &str,
        _params: serde_json::Value,
        _ctx: &PluginCtx,
    ) -> Result<serde_json::Value, PluginError> {
        Ok(serde_json::json!({ "method": method }))
    }
}

fn extra() -> Vec<Arc<dyn Plugin>> {
    vec![Arc::new(Extra("dev.flankr.plugins.extra"))]
}

fn clash() -> Vec<Arc<dyn Plugin>> {
    vec![Arc::new(Extra("dev.flankr.plugins.planning"))]
}

#[test]
fn an_extension_is_listed_after_the_builtin_ones_and_a_clash_is_left_out() {
    registry::extend(extra);
    registry::extend(clash);
    let names: Vec<(&str, &str)> = registry::builtin()
        .iter()
        .map(|p| (p.ns(), p.name()))
        .collect();
    assert_eq!(
        names,
        [
            ("dev.flankr.plugins.planning", "Planning"),
            ("dev.flankr.plugins.policy", "Plan policy"),
            ("dev.flankr.plugins.extra", "Extra"),
        ]
    );
}
