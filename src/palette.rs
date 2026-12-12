// Desktop equivalents of the native colors in android/EasyActivity.java.
use eframe::egui::Color32;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub outgoing: Color32,
    pub outgoing_ink: Color32,
    pub send: Color32,
    pub picked: Color32,
    pub highlight: Color32,
    pub ripple: Color32,
}

const DARK: Palette = Palette {
    bg: rgb(0x272a28),
    surface: rgb(0x3d453e),
    fg: rgb(0xf2f5ef),
    muted: rgb(0xbdc8bc),
    accent: rgb(0xb4df9b),
    outgoing: rgb(0x345a3b),
    outgoing_ink: rgb(0xeff9ee),
    send: rgb(0x427b48),
    picked: rgb(0x41644a),
    highlight: rgb(0x679964),
    ripple: Color32::from_rgba_premultiplied(0x33, 0x33, 0x33, 0x33),
};

const LIGHT: Palette = Palette {
    bg: rgb(0xf8f7f3),
    surface: rgb(0xeee9dd),
    fg: rgb(0x242e23),
    muted: rgb(0x716b60),
    accent: rgb(0x3c7137),
    outgoing: rgb(0xd5ecae),
    outgoing_ink: rgb(0x243618),
    send: rgb(0xc2e581),
    picked: rgb(0xe0efc9),
    highlight: rgb(0xb2d49a),
    ripple: Color32::from_black_alpha(0x22),
};

pub fn palette(dark: bool) -> &'static Palette {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

impl Palette {
    pub fn card(&self, picked: bool) -> Color32 {
        if picked {
            self.picked
        } else {
            self.surface
        }
    }

    pub fn bubble(&self, mine: bool, picked: bool, media: bool) -> (Color32, Color32) {
        let fill = if picked {
            self.picked
        } else if media {
            Color32::TRANSPARENT
        } else if mine {
            self.outgoing
        } else {
            self.surface
        };
        let ink = if media {
            self.muted
        } else if mine {
            self.outgoing_ink
        } else {
            self.fg
        };
        (fill, ink)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_colors_match_android() {
        let java: String = include_str!("../android/EasyActivity.java")
            .split_whitespace()
            .collect();
        let argb = |c: Color32| {
            let [r, g, b, a] = c.to_srgba_unmultiplied();
            format!("0x{a:02x}{r:02x}{g:02x}{b:02x}")
        };
        for (marker, dark, light) in [
            ("intbg()", DARK.bg, LIGHT.bg),
            ("intsurface()", DARK.surface, LIGHT.surface),
            ("intfg()", DARK.fg, LIGHT.fg),
            ("intmuted()", DARK.muted, LIGHT.muted),
            ("intaccent()", DARK.accent, LIGHT.accent),
            ("intoutgoing()", DARK.outgoing, LIGHT.outgoing),
            ("intoutgoingInk()", DARK.outgoing_ink, LIGHT.outgoing_ink),
            ("case\"send\":", DARK.send, LIGHT.send),
            ("rounded(on?", DARK.picked, LIGHT.picked),
            (
                "message.setHighlightColor(",
                DARK.highlight,
                LIGHT.highlight,
            ),
        ] {
            let (_, tail) = java.split_once(marker).expect(marker);
            let (_, colors) = tail.split_once("composerDark?").expect(marker);
            assert!(
                colors.starts_with(&format!("{}:{}", argb(dark), argb(light))),
                "{marker}"
            );
        }
    }

    #[test]
    fn picking_changes_only_the_bubble_background() {
        for p in [&LIGHT, &DARK] {
            for (mine, media, fill, ink) in [
                (false, false, p.surface, p.fg),
                (true, false, p.outgoing, p.outgoing_ink),
                (true, true, Color32::TRANSPARENT, p.muted),
                (false, true, Color32::TRANSPARENT, p.muted),
            ] {
                assert_eq!(p.bubble(mine, false, media), (fill, ink));
                assert_eq!(p.bubble(mine, true, media), (p.picked, ink));
            }
        }
    }
}
