//! Colours, taken from the NeoKit website so the hub matches the apps.

use gpui::{hsla, Hsla, Window, WindowAppearance};
use neokit_core::settings::Theme;

#[derive(Clone, Copy)]
pub struct Colors {
    pub background: Hsla,
    pub foreground: Hsla,
    pub card: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub secondary: Hsla,
    pub secondary_border: Hsla,
    pub secondary_foreground: Hsla,
    pub muted_foreground: Hsla,
    pub accent: Hsla,
    pub destructive: Hsla,
    pub constructive: Hsla,
    pub caution: Hsla,
    pub border: Hsla,
    pub sidebar: Hsla,
    pub tile: Hsla,
    pub amber: Hsla,
    pub amber_bg: Hsla,
    pub amber_border: Hsla,
}

fn hsl(h: f32, s: f32, l: f32) -> Hsla {
    hsla(h / 360., s / 100., l / 100., 1.)
}

impl Colors {
    pub fn dark() -> Self {
        Self {
            background: hsl(0., 0., 5.),
            foreground: hsl(0., 0., 87.),
            card: hsl(0., 0., 7.),
            primary: hsl(200., 90., 52.),
            primary_foreground: hsl(0., 0., 100.),
            secondary: hsl(204., 100., 12.),
            secondary_border: hsl(204., 100., 15.),
            secondary_foreground: hsl(200., 98., 61.),
            muted_foreground: hsl(0., 0., 55.),
            accent: hsl(0., 0., 14.),
            destructive: hsl(0., 83., 58.),
            constructive: hsl(141., 71., 48.),
            caution: hsl(38., 92., 60.),
            border: hsl(0., 0., 16.),
            sidebar: hsl(0., 0., 7.),
            tile: hsl(0., 0., 14.),
            amber: hsl(38., 92., 60.),
            amber_bg: hsl(38., 80., 11.),
            amber_border: hsl(38., 80., 16.),
        }
    }

    pub fn light() -> Self {
        Self {
            background: hsl(0., 0., 100.),
            foreground: hsl(0., 0., 11.),
            card: hsl(0., 0., 100.),
            primary: hsl(200., 90., 52.),
            primary_foreground: hsl(0., 0., 100.),
            secondary: hsl(204., 100., 97.),
            secondary_border: hsl(204., 100., 94.),
            secondary_foreground: hsl(200., 98., 39.),
            muted_foreground: hsl(0., 0., 46.),
            accent: hsl(0., 0., 95.),
            destructive: hsl(0., 83., 50.),
            constructive: hsl(141., 71., 40.),
            caution: hsl(38., 92., 45.),
            border: hsl(0., 0., 90.),
            sidebar: hsl(0., 0., 97.),
            // App logos are white, so their tiles stay dark in the light theme.
            tile: hsl(0., 0., 11.),
            amber: hsl(32., 90., 38.),
            amber_bg: hsl(45., 100., 95.),
            amber_border: hsl(45., 100., 88.),
        }
    }

    pub fn for_window(theme: Theme, window: &Window) -> Self {
        let dark = match theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }
}
