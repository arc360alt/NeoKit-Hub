//! Icons, logos and the Inter font, built into the binary.

use gpui::{App, AssetSource, SharedString};
use std::borrow::Cow;

macro_rules! embed {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../../../assets/", $path)))),*]
    };
}

static FILES: &[(&str, &[u8])] = embed![
    "logos/neokit.svg",
    "logos/neocut.svg",
    "logos/neoimage.svg",
    "logos/scatter.svg",
    "logos/neotool.svg",
    "icons/airplane.svg",
    "icons/apps.svg",
    "icons/arrow-right.svg",
    "icons/check.svg",
    "icons/close.svg",
    "icons/download.svg",
    "icons/drive.svg",
    "icons/folder.svg",
    "icons/github.svg",
    "icons/globe.svg",
    "icons/info.svg",
    "icons/lock.svg",
    "icons/maximize.svg",
    "icons/minimize.svg",
    "icons/refresh.svg",
    "icons/settings.svg",
    "icons/trash.svg",
];

static FONTS: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Bold.ttf"),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(file(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(FILES
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}

pub fn file(path: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

pub fn load_fonts(cx: &mut App) {
    let fonts = FONTS.iter().map(|f| Cow::Borrowed(*f)).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("neokit: couldn't load the Inter font: {e}");
    }
}
