//! Starting installed apps: each runs in its own `neokit-runtime` process.

use neokit_core::{packs, paths, Registry};
use std::process::{Child, Command};

pub fn runtime_path() -> std::path::PathBuf {
    std::env::var_os("NEOKIT_RUNTIME")
        .map(Into::into)
        .unwrap_or_else(|| paths::sibling_exe("neokit-runtime"))
}

/// Starts an installed app. A second start of an app that is already open
/// opens another window of it (the runtime hands the request over).
pub fn start(id: &str, path: Option<&str>) -> Result<Child, String> {
    let registry = Registry::load();
    let entry = registry
        .app(id)
        .ok_or_else(|| format!("there is no app called \"{id}\""))?;
    if packs::installed(id).is_none() {
        return Err(format!("{} isn't installed. Install it from NeoKit Hub.", entry.name));
    }
    let runtime = runtime_path();
    if !runtime.is_file() {
        return Err(format!(
            "the NeoKit runtime is missing (looked for {}). Build it with `cargo build -p neokit-runtime`.",
            runtime.display()
        ));
    }
    let mut cmd = Command::new(&runtime);
    cmd.arg(format!("--app={id}"));
    if let Some(path) = path.filter(|p| p.starts_with('/')) {
        cmd.arg(format!("--path={path}"));
    }
    cmd.spawn()
        .map_err(|e| format!("couldn't start {}: {e}", entry.name))
}
