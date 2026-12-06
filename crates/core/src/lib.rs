//! Shared by the NeoKit hub (`neokit`) and the app runtime (`neokit-runtime`).

pub mod desktop;
pub mod packs;
pub mod paths;
pub mod registry;
pub mod serve;
pub mod settings;

pub use registry::{AppEntry, Registry};

/// The origin an installed app is served at inside the runtime. `.localhost`
/// never leaves the machine, and Chromium treats it as a secure context, so
/// storage, OPFS, service workers and the rest of the web platform work.
pub fn app_origin(id: &str) -> String {
    format!("https://{id}.localhost")
}

/// Human-readable size: "820 KB", "4.2 MB", "61 MB", "1.3 GB".
pub fn format_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    if b < 1e6 {
        format!("{} KB", ((b / 1e3).round() as u64).max(1))
    } else if b < 1e7 {
        format!("{:.1} MB", b / 1e6)
    } else if b < 1e9 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.1} GB", b / 1e9)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_sizes() {
        assert_eq!(super::format_bytes(512), "1 KB");
        assert_eq!(super::format_bytes(4_200_000), "4.2 MB");
        assert_eq!(super::format_bytes(61_000_000), "61 MB");
        assert_eq!(super::format_bytes(1_300_000_000), "1.3 GB");
    }
}
