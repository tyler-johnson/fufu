//! Antigravity CLI's own plugin loader against fufu's global plugin. `agy
//! plugin list` reads the plugin without an account or a model; the
//! authenticated session evidence is in `fixtures/antigravity/`.
//!
//! Needs `agy` on `PATH`. Skips with a line when it is absent, and fails
//! instead under `FF_LIVE=1`, which is how CI runs it.

mod support;

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;
use support::{client_env, hook, live_client, repo, run_within, scratch_home, unhook};

fn list(client: &Path, home: &Path, cwd: &Path) -> Value {
    let mut command = Command::new(client);
    client_env(&mut command, home, cwd);
    command.args(["plugin", "list", "--json"]);
    let out = run_within(&mut command, Duration::from_secs(30));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    serde_json::from_slice(&out.stdout).expect("agy plugin list JSON")
}

#[test]
fn antigravity_loads_the_plugin_hook_and_skill_and_forgets_them_on_unhook() {
    let Some(agy) = live_client("agy") else {
        return;
    };
    let fx = repo();
    let home = scratch_home(&fx, ".gemini/antigravity-cli");
    assert_eq!(list(&agy, &home, &fx.path()), serde_json::json!([]));
    hook(&home, &fx.path(), "antigravity");
    let plugins = list(&agy, &home, &fx.path());
    let plugins = plugins.as_array().unwrap();
    assert_eq!(plugins.len(), 1, "{plugins:?}");
    let plugin = &plugins[0];
    assert_eq!(plugin["name"], "fufu", "{plugin}");
    assert_eq!(plugin["enabled"], true, "{plugin}");
    assert_eq!(plugin["version"], env!("CARGO_PKG_VERSION"), "{plugin}");
    assert_eq!(
        Path::new(plugin["path"].as_str().unwrap()),
        home.join(".gemini")
            .join("config")
            .join("plugins")
            .join("fufu"),
    );
    assert_eq!(plugin["skills"], serde_json::json!(["fufu"]), "{plugin}");
    assert_eq!(plugin["hooks"], serde_json::json!(["fufu"]), "{plugin}");
    unhook(&home, &fx.path(), "antigravity");
    assert_eq!(list(&agy, &home, &fx.path()), serde_json::json!([]));
}
