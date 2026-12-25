use anyhow::Result;
use cairo::{Context as CairoCtx, ImageSurface};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::io::Cursor;

const EXALTED_ICON_PNG: &[u8] = include_bytes!("../assets/exalted-icon-64.png");

thread_local! {
    static CACHED_BRAND_ICON: RefCell<Option<ImageSurface>> = const { RefCell::new(None) };
}

pub type Rgb = (f64, f64, f64);

/// Clean appearance mode: Dark (authentic Path of Exile 2 Trade site pure-black search/results style)
/// and Light (clean crisp high-contrast light mode), live-toggleable and saved automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// Seven WCAG-AA-verified Aperture accent presets persisted in `WidgetsConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeAccent {
    #[default]
    Blue,
    Champagne,
    Violet,
    Rose,
    Orange,
    Emerald,
    Slate,
}

impl ThemeAccent {
    pub const ALL: &'static [ThemeAccent] = &[
        ThemeAccent::Blue,
        ThemeAccent::Champagne,
        ThemeAccent::Violet,
        ThemeAccent::Rose,
        ThemeAccent::Orange,
        ThemeAccent::Emerald,
        ThemeAccent::Slate,
    ];

    #[allow(dead_code)]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Champagne => "champagne",
            Self::Violet => "violet",
            Self::Rose => "rose",
            Self::Orange => "orange",
            Self::Emerald => "emerald",
            Self::Slate => "slate",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Champagne => "Champagne",
            Self::Violet => "Violet",
            Self::Rose => "Rose",
            Self::Orange => "Amber",
            Self::Emerald => "Emerald",
            Self::Slate => "Graphite",
        }
    }

    pub const fn swatch_rgb(self) -> Rgb {
        match self {
            Self::Blue => (0.173, 0.435, 0.839),      // #2c6fd6
            Self::Champagne => (0.780, 0.733, 0.682), // #c7bbae
            Self::Violet => (0.478, 0.267, 0.902),    // #7a44e6
            Self::Rose => (0.851, 0.149, 0.306),      // #d9264e
            Self::Orange => (0.773, 0.282, 0.078),    // #c54814
            Self::Emerald => (0.094, 0.663, 0.475),   // #18a979
            Self::Slate => (0.278, 0.333, 0.412),     // #475569
        }
    }
}

/// Semantic button tones matching the official Path of Exile 2 Trade search & results box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonTone {
    /// PoE2 Trade primary search/action CTA (deep navy-steel `#13385c` with crisp blue border).
    Primary,
    /// Flat dark gunmetal control (`#16191f` with crisp 1px slate border).
    Neutral,
    /// Active selected filter / tab highlight (steel-blue `#122940` + `#4c82b8` rim).
    AccentSoft,
    /// Active stat filter / positive toggle (deep emerald-black `#0f261c` + `#2c7a52` rim).
    GoodSoft,
    /// PoE2 Trade `Direct Whisper` / `Whisper Seller` action button (rich emerald `#144a32` + `#35a16a` rim).
    GoodSolid,
    /// PoE2 Trade currency / amber caution badge (`#21190c` + `#8c6d32` rim).
    WarnSoft,
    /// Destructive / Close / Reset / Corrupted button (`#241011` + `#782c2c` rim).
    BadSoft,
}

/// Complete semantic color palette for both PoE2 Trade Black (Dark) and Light modes.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub mode: ThemeMode,

    // Surfaces
    pub bg: Rgb,
    pub surface: Rgb,
    pub surface_2: Rgb,
    pub surface_subtle: Rgb,
    pub seg_bg: Rgb,
    pub seg_on: Rgb,
    pub hover: Rgb,

    // Ink
    pub ink: Rgb,
    pub ink_2: Rgb,
    pub ink_3: Rgb,
    pub ink_4: Rgb,

    // Borders
    pub line: Rgb,
    pub line_2: Rgb,
    pub line_hover: Rgb,

    // Accent (PoE2 Trade steel-blue / warm sand highlights)
    pub accent: Rgb,
    pub accent_hover: Rgb,
    pub accent_strong: Rgb,
    pub accent_soft: Rgb,
    pub accent_line: Rgb,
    pub cta_ink: Rgb,

    // Semantic Status
    pub good: Rgb,
    pub good_soft: Rgb,
    pub good_line: Rgb,
    pub warn: Rgb,
    pub warn_icon: Rgb,
    pub warn_soft: Rgb,
    pub warn_line: Rgb,
    pub bad: Rgb,
    pub bad_soft: Rgb,
    pub bad_line: Rgb,
    pub teal: Rgb,
    pub teal_soft: Rgb,
    pub violet: Rgb,
    pub orange: Rgb,

    // PoE2 Item Modifiers (exact official PoE2 Trade item-box colors on pitch-black!)
    pub mod_blue: Rgb,
    pub mod_fractured: Rgb,
    pub mod_enchant: Rgb,
    pub mod_corrupted: Rgb,
    pub mod_tier: Rgb,
}

impl ThemePalette {
    /// Aperture Obsidian Dark theme (`#101113` canvas, `#181a1e` surface, `#21242a` raised)
    /// paired with WCAG-AA-verified neutral inks and authentic Path of Exile 2 rarity & mod accents.
    pub const fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,

            // Aperture Obsidian progressive-lightness dark surfaces
            bg: (0.063, 0.067, 0.075),             // #101113 (obsidian outer canvas)
            surface: (0.094, 0.102, 0.118),        // #181a1e (elevated surface step)
            surface_2: (0.129, 0.141, 0.165),      // #21242a (raised controls / hover)
            surface_subtle: (0.047, 0.051, 0.059), // #0c0d0f (recessed input / artwork well)
            seg_bg: (0.094, 0.102, 0.118),         // #181a1e (segmented track)
            seg_on: (0.153, 0.169, 0.200),         // #272b33 (active tab thumb)
            hover: (0.129, 0.141, 0.165),          // #21242a (button / row hover)

            // 4 WCAG-AA-verified text roles on #101113 & #181a1e
            ink: (0.933, 0.941, 0.953),   // #eef0f3
            ink_2: (0.710, 0.729, 0.769), // #b5bac4
            ink_3: (0.584, 0.608, 0.659), // #959ba8
            ink_4: (0.518, 0.545, 0.600), // #848b99

            // Quiet 7% structural hairline + >= 3:1 input edge
            line: (0.153, 0.165, 0.188),       // subtle obsidian hairline
            line_2: (0.220, 0.235, 0.271),     // interactive / frame divider
            line_hover: (0.427, 0.451, 0.506), // #6d7381 (>= 3:1 input border)

            // Aperture Brand Blue (slightly desaturated for low-glare dark mode)
            accent: (0.173, 0.435, 0.839),        // #2c6fd6
            accent_hover: (0.239, 0.498, 0.894),  // #3d7fe4
            accent_strong: (0.455, 0.690, 1.000), // #74b0ff (7.8:1 AA on #181a1e)
            accent_soft: (0.086, 0.141, 0.227),   // #16243a
            accent_line: (0.192, 0.314, 0.490),   // #31507d
            cta_ink: (0.973, 0.980, 0.988),       // #f8fafc

            // Semantic Status & PoE2 Domain Colors
            good: (0.306, 0.784, 0.565),        // #4ec890
            good_soft: (0.075, 0.157, 0.122),   // #13281f
            good_line: (0.165, 0.455, 81.0 / 255.0), // #2a7451
            warn: (0.886, 0.678, 0.259),        // #e2ad42
            warn_icon: (0.937, 0.839, 0.451),   // #efd673
            warn_soft: (0.153, 0.125, 0.067),   // #272011
            warn_line: (0.455, 0.357, 0.165),   // #745b2a
            bad: (1.000, 0.549, 0.471),         // #ff8c78
            bad_soft: (0.192, 0.098, 0.086),    // #311916
            bad_line: (0.522, 0.235, 0.200),    // #853c33
            teal: (0.392, 0.824, 0.855),        // #64d2da
            teal_soft: (0.063, 0.157, 0.173),   // #10282c
            violet: (0.773, 0.714, 0.988),      // #c5b6fc
            orange: (0.953, 0.608, 0.310),      // #f39b4f

            // Official PoE2 Trade item-box modifier colors
            mod_blue: (0.549, 0.729, 0.973),      // #8cbaf8
            mod_fractured: (0.808, 0.706, 0.451), // #ceb473
            mod_enchant: (0.725, 0.765, 1.000),   // #b9c3ff
            mod_corrupted: (0.945, 0.353, 0.322), // #f15a52
            mod_tier: (0.584, 0.608, 0.659),      // #959ba8
        }
    }

    /// Aperture Alabaster Light theme (`#f4f6f9` canvas, `#fcfcfd` surface, `#eceff4` raised)
    /// with zero pure `#ffffff`/`#000000` glare and 4 WCAG-AA-verified neutral text roles.
    pub const fn light() -> Self {
        Self {
            mode: ThemeMode::Light,

            bg: (0.957, 0.965, 0.976),             // #f4f6f9
            surface: (0.988, 0.988, 0.992),        // #fcfcfd
            surface_2: (0.925, 0.937, 0.957),      // #eceff4
            surface_subtle: (0.988, 0.988, 0.992), // #fcfcfd
            seg_bg: (0.906, 0.922, 0.949),         // #e7ebf2
            seg_on: (0.988, 0.988, 0.992),         // #fcfcfd
            hover: (0.918, 0.929, 0.953),          // #eaedf3

            ink: (0.078, 0.098, 0.137),   // #141923
            ink_2: (0.251, 0.286, 0.349), // #404959
            ink_3: (0.333, 0.376, 0.451), // #556073
            ink_4: (0.373, 0.416, 0.490), // #5f6a7d

            line: (0.875, 0.894, 0.925),       // #dfe4ec
            line_2: (0.800, 0.831, 0.882),     // #ccd4e1
            line_hover: (0.467, 0.506, 0.576), // #778193 (>= 3:1 input border)

            accent: (0.114, 0.408, 0.863),        // #1d68dc
            accent_hover: (0.082, 0.345, 0.769),  // #1558c4
            accent_strong: (0.082, 0.345, 0.769), // #1558c4
            accent_soft: (0.910, 0.945, 1.000),   // #e8f1ff
            accent_line: (0.706, 0.804, 0.957),   // #b4cdf4
            cta_ink: (0.988, 0.988, 0.992),       // #fcfcfd

            good: (0.082, 0.467, 0.294),        // #15774b
            good_soft: (0.902, 0.957, 0.929),   // #e6f4ed
            good_line: (0.678, 0.859, 0.776),   // #addbc6
            warn: (0.541, 0.329, 0.000),        // #8a5400
            warn_icon: (0.529, 0.353, 0.000),   // #875a00
            warn_soft: (0.988, 0.953, 0.882),   // #fcf3e1
            warn_line: (0.902, 0.824, 0.635),   // #e6d2a2
            bad: (0.741, 0.216, 0.125),         // #bd3720
            bad_soft: (0.988, 0.918, 0.906),    // #fceae7
            bad_line: (0.929, 0.741, 0.714),    // #edbdb6
            teal: (0.055, 0.478, 0.518),        // #0e7a84
            teal_soft: (0.890, 0.961, 0.965),   // #e3f5f6
            violet: (0.412, 0.157, 0.812),      // #6928cf
            orange: (0.659, 0.267, 0.027),      // #a84407

            mod_blue: (0.082, 0.345, 0.769),      // #1558c4
            mod_fractured: (0.541, 0.329, 0.000), // #8a5400
            mod_enchant: (0.055, 0.478, 0.518),   // #0e7a84
            mod_corrupted: (0.741, 0.216, 0.125), // #bd3720
            mod_tier: (0.333, 0.376, 0.451),      // #556073
        }
    }

    #[allow(dead_code)]
    pub const fn for_dark(dark_mode: bool) -> Self {
        Self::for_theme(dark_mode, ThemeAccent::Blue)
    }

    /// Build an Aperture Dark or Light palette customized with any of the 7 accent presets.
    pub const fn for_theme(dark_mode: bool, accent: ThemeAccent) -> Self {
        let mut p = if dark_mode {
            Self::dark()
        } else {
            Self::light()
        };
        match (dark_mode, accent) {
            (_, ThemeAccent::Blue) => {}
            (true, ThemeAccent::Champagne) => {
                p.accent = (0.898, 0.875, 0.835);        // #e5dfd5
                p.accent_hover = (0.812, 0.776, 0.725);  // #cfc6b9
                p.accent_strong = (0.922, 0.902, 0.871); // #ebe6de
                p.accent_soft = (0.141, 0.145, 0.141);   // #242524
                p.accent_line = (0.561, 0.518, 0.463);   // #8f8476
                p.cta_ink = (0.082, 0.090, 0.086);       // #151716
            }
            (false, ThemeAccent::Champagne) => {
                p.accent = (0.184, 0.192, 0.188);        // #2f3130
                p.accent_hover = (0.278, 0.286, 0.282);  // #474948
                p.accent_strong = (0.184, 0.192, 0.188); // #2f3130
                p.accent_soft = (0.914, 0.894, 0.871);   // #e9e4de
                p.accent_line = (0.624, 0.576, 0.522);   // #9f9385
                p.cta_ink = (0.980, 0.969, 0.949);       // #faf7f2
            }
            (true, ThemeAccent::Violet) => {
                p.accent = (0.478, 0.267, 0.902);        // #7a44e6
                p.accent_hover = (0.553, 0.361, 0.941);  // #8d5cf0
                p.accent_strong = (0.776, 0.714, 0.996); // #c6b6fe
                p.accent_soft = (0.137, 0.098, 0.259);   // #231942
                p.accent_line = (0.357, 0.173, 0.702);   // #5b2cb3
                p.cta_ink = (0.973, 0.980, 0.988);
            }
            (false, ThemeAccent::Violet) => {
                p.accent = (0.455, 0.227, 0.878);        // #743ae0
                p.accent_hover = (0.384, 0.169, 0.788);  // #622bc9
                p.accent_strong = (0.384, 0.169, 0.788); // #622bc9
                p.accent_soft = (0.949, 0.933, 0.996);   // #f2eefe
                p.accent_line = (0.831, 0.776, 0.984);   // #d4c6fb
                p.cta_ink = (0.988, 0.988, 0.992);
            }
            (true, ThemeAccent::Rose) => {
                p.accent = (0.851, 0.149, 0.306);        // #d9264e
                p.accent_hover = (0.922, 0.235, 0.388);  // #eb3c63
                p.accent_strong = (0.992, 0.643, 0.702); // #fda4b3
                p.accent_soft = (0.212, 0.082, 0.125);   // #361520
                p.accent_line = (0.541, 0.125, 0.239);   // #8a203d
                p.cta_ink = (0.973, 0.980, 0.988);
            }
            (false, ThemeAccent::Rose) => {
                p.accent = (0.831, 0.110, 0.275);        // #d41c46
                p.accent_hover = (0.702, 0.078, 0.220);  // #b31438
                p.accent_strong = (0.702, 0.078, 0.220); // #b31438
                p.accent_soft = (0.996, 0.941, 0.949);   // #fef0f2
                p.accent_line = (0.984, 0.780, 0.816);   // #fbc7d0
                p.cta_ink = (0.988, 0.988, 0.992);
            }
            (true, ThemeAccent::Orange) => {
                p.accent = (0.773, 0.282, 0.078);        // #c54814
                p.accent_hover = (0.867, 0.353, 0.125);  // #dd5a20
                p.accent_strong = (0.992, 0.725, 0.451); // #fdb973
                p.accent_soft = (0.200, 0.110, 0.055);   // #331c0e
                p.accent_line = (0.494, 0.200, 0.082);   // #7e3315
                p.cta_ink = (0.973, 0.980, 0.988);
            }
            (false, ThemeAccent::Orange) => {
                p.accent = (0.737, 0.251, 0.055);        // #bc400e
                p.accent_hover = (0.604, 0.200, 0.039);  // #9a330a
                p.accent_strong = (0.659, 0.216, 0.039); // #a8370a
                p.accent_soft = (0.996, 0.961, 0.925);   // #fef5ec
                p.accent_line = (0.973, 0.812, 0.659);   // #f8cfa8
                p.cta_ink = (0.988, 0.988, 0.992);
            }
            (true, ThemeAccent::Emerald) => {
                p.accent = (0.094, 0.663, 0.475);        // #18a979
                p.accent_hover = (0.161, 0.745, 0.549);  // #29be8c
                p.accent_strong = (0.424, 0.894, 0.718); // #6ce4b7
                p.accent_soft = (0.059, 0.165, 0.129);   // #0f2a21
                p.accent_line = (0.090, 0.400, 0.298);   // #17664c
                p.cta_ink = (0.024, 0.106, 0.067);       // #061b11
            }
            (false, ThemeAccent::Emerald) => {
                p.accent = (0.035, 0.459, 0.329);        // #097554
                p.accent_hover = (0.027, 0.373, 0.267);  // #075f44
                p.accent_strong = (0.027, 0.400, 0.286); // #076649
                p.accent_soft = (0.918, 0.976, 0.953);   // #eaf9f3
                p.accent_line = (0.655, 0.910, 0.808);   // #a7e8ce
                p.cta_ink = (0.988, 0.988, 0.992);
            }
            (true, ThemeAccent::Slate) => {
                p.accent = (0.369, 0.439, 0.529);        // #5e7087
                p.accent_hover = (0.447, 0.522, 0.616);  // #72859d
                p.accent_strong = (0.796, 0.835, 0.882); // #cbd5e1
                p.accent_soft = (0.114, 0.137, 0.173);   // #1d232c
                p.accent_line = (0.282, 0.337, 0.416);   // #48566a
                p.cta_ink = (0.973, 0.980, 0.988);
            }
            (false, ThemeAccent::Slate) => {
                p.accent = (0.200, 0.255, 0.333);        // #334155
                p.accent_hover = (0.118, 0.161, 0.231);  // #1e293b
                p.accent_strong = (0.118, 0.161, 0.231); // #1e293b
                p.accent_soft = (0.933, 0.949, 0.969);   // #eef2f7
                p.accent_line = (0.780, 0.824, 0.878);   // #c7d2e0
                p.cta_ink = (0.988, 0.988, 0.992);
            }
        }
        p
    }

    pub fn is_dark(&self) -> bool {
        self.mode.is_dark()
    }

    /// Official PoE2 Trade item rarity banner `(bg, border, left_bar, title_ink)`.
    pub fn rarity_palette(&self, rarity: &str) -> (Rgb, Rgb, Rgb, Rgb) {
        if self.is_dark() {
            match rarity.to_lowercase().as_str() {
                "unique" => (
                    (0.145, 0.071, 0.031), // deep unique brown-black
                    (0.549, 0.298, 0.118), // #8c4c1e
                    (0.875, 0.506, 0.220), // #df8138
                    (0.953, 0.569, 0.267), // #f39144
                ),
                "rare" => (
                    (0.125, 0.106, 0.047), // classic PoE2 rare header tint
                    (0.525, 0.447, 0.212), // #867236
                    (0.878, 0.741, 0.345), // #e0bd58
                    (1.000, 0.980, 0.518), // #fffa84 (authentic PoE2 #ffff77 rare yellow!)
                ),
                "magic" => (
                    (0.059, 0.075, 0.165), // classic magic header tint
                    (0.286, 0.333, 0.651), // #4955a6
                    (0.533, 0.553, 1.000), // #888dff
                    (0.620, 0.651, 1.000), // #9ea6ff
                ),
                "gem" => (
                    (0.039, 0.118, 0.114),
                    (0.141, 0.478, 0.455),
                    (0.247, 0.788, 0.745),
                    (0.459, 0.902, 0.867),
                ),
                "currency" => (
                    (0.114, 0.102, 0.067),
                    (0.439, 0.392, 0.267),
                    (0.753, 0.690, 0.510),
                    (0.867, 0.812, 0.643),
                ),
                _ => (self.surface_2, self.line_2, self.ink_3, self.ink),
            }
        } else {
            match rarity.to_lowercase().as_str() {
                "unique" => (
                    (1.000, 0.945, 0.902),
                    (0.922, 0.749, 0.616),
                    (0.729, 0.322, 0.047),
                    (0.588, 0.239, 0.016),
                ),
                "rare" => (
                    (0.996, 0.969, 0.902),
                    (0.898, 0.808, 0.569),
                    (0.765, 0.525, 0.071),
                    (0.490, 0.306, 0.000),
                ),
                "magic" => (
                    self.accent_soft,
                    self.accent_line,
                    self.accent,
                    self.accent_strong,
                ),
                "gem" => (
                    self.teal_soft,
                    (0.678, 0.867, 0.882),
                    self.teal,
                    (0.035, 0.365, 0.400),
                ),
                "currency" => (
                    (0.965, 0.949, 0.906),
                    (0.863, 0.812, 0.698),
                    (0.529, 0.416, 0.173),
                    (0.408, 0.310, 0.102),
                ),
                _ => (self.surface_2, self.line_2, self.ink_3, self.ink),
            }
        }
    }

    /// Subtle muted-accent inline wiki hyperlink styling (`AS-C04` >= 4.5:1 contrast, `AS-V05` restraint).
    /// Returns `(hovered_text_rgb, underline_rgb, resting_underline_alpha, hover_pill_bg)`.
    pub fn wiki_link_style(&self) -> (Rgb, Rgb, f64, Rgb) {
        if self.is_dark() {
            (self.accent_strong, self.accent_strong, 0.45, self.accent_soft)
        } else {
            (self.accent_strong, self.accent, 0.45, self.accent_soft)
        }
    }

    /// Button `(fill, border, text_color)` matching PoE2 Trade's clean sharp controls.
    pub fn button_colors(&self, tone: ButtonTone, is_hover: bool) -> (Rgb, Rgb, Rgb) {
        match tone {
            ButtonTone::Primary => (
                if is_hover {
                    self.accent_hover
                } else {
                    self.accent
                },
                if self.is_dark() {
                    if is_hover {
                        (0.373, 0.600, 0.847)
                    } else {
                        self.accent_line
                    }
                } else if is_hover {
                    self.accent_hover
                } else {
                    self.accent
                },
                self.cta_ink,
            ),
            ButtonTone::GoodSolid => {
                if self.is_dark() {
                    let fill = if is_hover {
                        (0.114, 0.384, 0.251)
                    } else {
                        (0.082, 0.302, 0.196)
                    };
                    let bd = if is_hover { self.good } else { self.good_line };
                    (fill, bd, self.cta_ink)
                } else {
                    let fill = if is_hover {
                        (0.067, 0.404, 0.255)
                    } else {
                        self.good
                    };
                    (fill, fill, self.cta_ink)
                }
            }
            ButtonTone::AccentSoft => (
                if is_hover {
                    if self.is_dark() {
                        (0.098, 0.204, 0.322)
                    } else {
                        (0.859, 0.922, 0.992)
                    }
                } else {
                    self.accent_soft
                },
                if is_hover {
                    self.accent_strong
                } else {
                    self.accent_line
                },
                self.accent_strong,
            ),
            ButtonTone::GoodSoft => (
                if is_hover {
                    if self.is_dark() {
                        (0.082, 0.208, 0.141)
                    } else {
                        (0.835, 0.937, 0.890)
                    }
                } else {
                    self.good_soft
                },
                if is_hover { self.good } else { self.good_line },
                self.good,
            ),
            ButtonTone::WarnSoft => (
                if is_hover {
                    if self.is_dark() {
                        (0.176, 0.137, 0.067)
                    } else {
                        (0.992, 0.941, 0.820)
                    }
                } else {
                    self.warn_soft
                },
                if is_hover { self.warn } else { self.warn_line },
                self.warn,
            ),
            ButtonTone::BadSoft => (
                if is_hover {
                    if self.is_dark() {
                        (0.231, 0.090, 0.090)
                    } else {
                        (0.980, 0.871, 0.859)
                    }
                } else {
                    self.bad_soft
                },
                if is_hover { self.bad } else { self.bad_line },
                self.bad,
            ),
            ButtonTone::Neutral => {
                let fill = if self.is_dark() {
                    if is_hover {
                        self.hover
                    } else {
                        self.surface_2
                    }
                } else if is_hover {
                    self.hover
                } else {
                    self.surface
                };
                let bd = if is_hover {
                    self.line_hover
                } else {
                    self.line_2
                };
                (fill, bd, self.ink)
            }
        }
    }

    /// Adapt any semantic/legacy RGB panel fill + border pair into the active theme.
    #[allow(dead_code)]
    pub fn adapt_panel(&self, bg: Rgb, border: Rgb) -> (Rgb, Rgb) {
        let (r, g, b) = bg;
        let (br, bgc, bb) = border;

        if (g > r + 0.05 && g > b + 0.01) || (bgc > br + 0.22 && bgc > bb + 0.15) {
            return (self.good_soft, self.good_line);
        }
        if (r > g + 0.11 && r > b + 0.11) || (br > 0.72 && bgc < 0.48 && bb < 0.45) {
            return (self.bad_soft, self.bad_line);
        }
        if r > 0.18 && g > 0.11 && b < 0.10 {
            return (self.warn_soft, self.warn_line);
        }
        if (br > 0.86 && bgc > 0.70 && bb < 0.62) || (bb > br + 0.18 && bb > 0.72) {
            let fill = if (r + g + b) < 0.18 {
                self.surface
            } else {
                self.surface_2
            };
            return (fill, self.accent_line);
        }
        if (r + g + b) < 0.155 {
            return (
                if self.is_dark() {
                    self.bg
                } else {
                    self.surface
                },
                self.line_2,
            );
        }
        (self.surface, self.line)
    }

    /// Map legacy button `(bg, border)` colors into a clean semantic `ButtonTone`.
    pub fn classify_button_tone(&self, bg: Rgb, border: Rgb) -> ButtonTone {
        let (r, g, b) = bg;
        let (br, bgc, bb) = border;

        if (r > g + 0.08 && r > b + 0.08 && g < 0.16)
            || (br > 0.64 && bgc < 0.45 && bb < 0.42)
        {
            return ButtonTone::BadSoft;
        }
        if (g > r + 0.06 && g > b + 0.02) || (bgc > br + 0.22 && bgc > bb + 0.15) {
            if g >= 0.24 {
                return ButtonTone::GoodSolid;
            }
            return ButtonTone::GoodSoft;
        }
        if (r > 0.16 && g > 0.12 && b < 0.12) || (br > 0.84 && bgc > 0.68 && bb < 0.60) {
            return ButtonTone::AccentSoft;
        }
        if bb > br + 0.20 && b > r + 0.05 {
            return ButtonTone::AccentSoft;
        }
        ButtonTone::Neutral
    }

    /// Adapt any text RGB color so every single line has crisp high contrast in both Dark & Light.
    pub fn adapt_text(&self, rgb: Rgb) -> Rgb {
        let (r, g, b) = rgb;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let chroma = max_c - min_c;
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;

        if self.is_dark() {
            if chroma < 0.16 {
                return if lum >= 0.72 {
                    self.ink
                } else if lum >= 0.55 {
                    self.ink_2
                } else {
                    self.ink_3
                };
            }
            if g > r + 0.16 && g > b + 0.10 {
                return self.good;
            }
            if r > g + 0.24 && r > b + 0.24 {
                return self.bad;
            }
            if r > 0.72 && g > 0.52 && b < 0.60 {
                return self.warn;
            }
            if b > r + 0.15 && g > 0.70 {
                return self.teal;
            }
            if b > r + 0.15 {
                return self.accent_strong;
            }
            return rgb;
        }

        if chroma < 0.16 {
            if lum < 0.28 {
                return self.ink;
            }
            if lum >= 0.74 {
                return self.ink;
            }
            if lum >= 0.52 {
                return self.ink_2;
            }
            return self.ink_3;
        }
        if g > r + 0.14 && g > b + 0.08 {
            return self.good;
        }
        if r > g + 0.22 && r > b + 0.22 {
            return self.bad;
        }
        if r > 0.80 && g > 0.35 && g < 0.65 && b < 0.36 {
            return self.orange;
        }
        if r > 0.66 && g > 0.45 && b < 0.62 {
            return self.warn;
        }
        if b > r + 0.12 && g > 0.68 {
            return self.teal;
        }
        if b > r + 0.12 {
            return self.accent_strong;
        }
        if r > 0.55 && b > 0.65 && g < 0.62 {
            return self.violet;
        }
        self.ink
    }
}

/// Aperture outer window frame: obsidian/alabaster canvas, smooth 10px corners, quiet hairline border.
pub fn draw_window_frame(
    cr: &CairoCtx,
    width: i32,
    height: i32,
    alpha: f64,
    pal: &ThemePalette,
    accent_border: Option<Rgb>,
    thick_border: bool,
) -> Result<()> {
    let w = width as f64;
    let h = height as f64;
    let radius = 10.0;

    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, radius);
    cr.set_source_rgba(pal.bg.0, pal.bg.1, pal.bg.2, alpha);
    cr.fill_preserve()?;

    let bd = accent_border.unwrap_or(pal.line_2);
    let bd_alpha = if accent_border.is_some() {
        if thick_border { 0.96 } else { 0.86 }
    } else if pal.is_dark() {
        0.58
    } else {
        0.85
    };
    cr.set_source_rgba(bd.0, bd.1, bd.2, bd_alpha);
    cr.set_line_width(if thick_border { 1.5 } else { 1.0 });
    cr.stroke()?;
    Ok(())
}

/// Flat dark PoE2 Trade top header strip with crisp bottom separator hairline.
pub fn draw_header_band(
    cr: &CairoCtx,
    width: i32,
    band_h: f64,
    alpha: f64,
    pal: &ThemePalette,
) -> Result<()> {
    let w = width as f64;
    let r = 3.0;
    let deg = std::f64::consts::PI / 180.0;
    cr.new_sub_path();
    cr.arc(w - 1.5 - r, 1.5 + r, r, -90.0 * deg, 0.0);
    cr.line_to(w - 1.5, band_h);
    cr.line_to(1.5, band_h);
    cr.arc(1.5 + r, 1.5 + r, r, 180.0 * deg, 270.0 * deg);
    cr.close_path();
    cr.set_source_rgba(pal.surface.0, pal.surface.1, pal.surface.2, alpha);
    cr.fill()?;

    cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.96);
    cr.set_line_width(1.0);
    cr.move_to(1.5, band_h);
    cr.line_to(w - 1.5, band_h);
    cr.stroke()?;
    Ok(())
}

/// Crisp embedded Exalted Orb brand icon (8.9 KB transparent 64×64 PNG, decoded once per thread!).
pub fn draw_brand_mark(cr: &CairoCtx, x: f64, y: f64, size: f64, _pal: &ThemePalette) -> Result<()> {
    let drawn = CACHED_BRAND_ICON.with(|cell| -> Result<bool> {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            if let Ok(surf) = ImageSurface::create_from_png(&mut Cursor::new(EXALTED_ICON_PNG)) {
                *opt = Some(surf);
            }
        }
        if let Some(ref surf) = *opt {
            let sw = surf.width() as f64;
            let sh = surf.height() as f64;
            if sw > 0.0 && sh > 0.0 {
                let scale = (size / sw).min(size / sh);
                let dx = x + (size - sw * scale) / 2.0;
                let dy = y + (size - sh * scale) / 2.0;
                cr.save()?;
                cr.translate(dx, dy);
                cr.scale(scale, scale);
                cr.set_source_surface(surf, 0.0, 0.0)?;
                cr.source().set_filter(cairo::Filter::Best);
                cr.paint()?;
                cr.restore()?;
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    if drawn {
        return Ok(());
    }
    Ok(())
}

/// Clean Aperture rarity header banner (soft full-surface tint + subtle border, zero one-sided stripe).
/// Returns the high-contrast `title_ink` RGB.
pub fn draw_item_banner(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rarity: &str,
    pal: &ThemePalette,
) -> Result<Rgb> {
    let (bg, border, _bar, title_ink) = pal.rarity_palette(rarity);
    rounded_rect(cr, x, y, w, h, 8.0);
    cr.set_source_rgba(bg.0, bg.1, bg.2, 0.96);
    cr.fill_preserve()?;
    cr.set_source_rgba(border.0, border.1, border.2, 0.65);
    cr.set_line_width(1.0);
    cr.stroke()?;

    Ok(title_ink)
}

/// Quiet 1px horizontal divider hairline capped at 6%–8% foreground ink opacity (`AS-B04`).
pub fn draw_divider(cr: &CairoCtx, x0: f64, x1: f64, y: f64, pal: &ThemePalette) -> Result<()> {
    let a = if pal.is_dark() { 0.08 } else { 0.09 };
    cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, a);
    cr.set_line_width(1.0);
    cr.move_to(x0, y);
    cr.line_to(x1, y);
    cr.stroke()?;
    Ok(())
}

/// Quiet top header band inside a tonal surface panel.
pub fn draw_section_header(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pal: &ThemePalette,
) -> Result<()> {
    let r = 8.0;
    let deg = std::f64::consts::PI / 180.0;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -90.0 * deg, 0.0);
    cr.line_to(x + w, y + h);
    cr.line_to(x, y + h);
    cr.arc(x + r, y + r, r, 180.0 * deg, 270.0 * deg);
    cr.close_path();
    cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.65);
    cr.fill()?;
    draw_divider(cr, x + 1.0, x + w - 1.0, y + h, pal)?;
    Ok(())
}

/// Recessed label cell beside numeric inputs.
pub fn draw_filter_label_cell(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pal: &ThemePalette,
) -> Result<()> {
    rounded_rect(cr, x, y, w, h, 5.0);
    cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.96);
    cr.fill_preserve()?;
    cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.72);
    cr.set_line_width(1.0);
    cr.stroke()?;
    Ok(())
}

/// Aperture container surface respecting concentric radius (up to 12px) with quiet subtle border.
#[allow(clippy::too_many_arguments)]
pub fn draw_card_surface(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fill: Rgb,
    border: Rgb,
    radius: f64,
) -> Result<()> {
    let r = radius.clamp(0.0, 12.0);
    let r_eff = if r <= 3.0 { (r * 2.4).min(8.0) } else { r };
    rounded_rect(cr, x, y, w, h, r_eff);
    cr.set_source_rgba(fill.0, fill.1, fill.2, 0.98);
    cr.fill_preserve()?;
    cr.set_source_rgba(border.0, border.1, border.2, 0.55);
    cr.set_line_width(1.0);
    cr.stroke()?;
    Ok(())
}

/// Concentric Aperture segmented switcher track (`AS-R05`, uniform 3px inset).
pub fn draw_segmented_track(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
    pal: &ThemePalette,
) -> Result<()> {
    let r = radius.clamp(8.0, 10.0);
    rounded_rect(cr, x, y, w, h, r);
    cr.set_source_rgba(pal.seg_bg.0, pal.seg_bg.1, pal.seg_bg.2, 0.98);
    cr.fill()?;
    Ok(())
}

/// Concentric active thumb inside an Aperture segmented track (zero legacy gold top bar).
pub fn draw_segmented_active(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
    pal: &ThemePalette,
) -> Result<()> {
    let r = radius.clamp(5.0, 7.0);
    rounded_rect(cr, x, y, w, h, r);
    cr.set_source_rgba(pal.seg_on.0, pal.seg_on.1, pal.seg_on.2, 1.0);
    cr.fill_preserve()?;
    cr.set_source_rgba(
        pal.ink.0,
        pal.ink.1,
        pal.ink.2,
        if pal.is_dark() { 0.10 } else { 0.12 },
    );
    cr.set_line_width(0.9);
    cr.stroke()?;
    Ok(())
}

/// Crisp online/status indicator dot with subtle halo.
pub fn draw_status_dot(
    cr: &CairoCtx,
    cx: f64,
    cy: f64,
    radius: f64,
    color: Rgb,
    halo: Option<Rgb>,
) -> Result<()> {
    cr.new_path();
    if let Some(h) = halo {
        cr.arc(cx, cy, radius + 2.2, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(h.0, h.1, h.2, 0.85);
        cr.fill()?;
    }
    cr.arc(cx, cy, radius, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(color.0, color.1, color.2, 1.0);
    cr.fill()?;
    Ok(())
}

pub fn rounded_rect(cr: &CairoCtx, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let deg = std::f64::consts::PI / 180.0;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -90.0 * deg, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, 90.0 * deg);
    cr.arc(x + r, y + h - r, r, 90.0 * deg, 180.0 * deg);
    cr.arc(x + r, y + r, r, 180.0 * deg, 270.0 * deg);
    cr.close_path();
}

/// Decodes the embedded golden Exalted-UI PNG into an EWMH `_NET_WM_ICON` `[width, height, argb...]`
/// payload (non-premultiplied ARGB32) for Linux taskbars/docks.
#[cfg(target_os = "linux")]
pub fn app_icon_net_wm_icon_argb() -> Option<Vec<u32>> {
    let mut cursor = Cursor::new(EXALTED_ICON_PNG);
    let mut surf = ImageSurface::create_from_png(&mut cursor).ok()?;
    let w = surf.width();
    let h = surf.height();
    let stride = surf.stride() as usize;
    if w <= 0 || h <= 0 {
        return None;
    }
    let data = surf.data().ok()?;
    let mut out = Vec::with_capacity(2 + (w as usize) * (h as usize));
    out.push(w as u32);
    out.push(h as u32);
    for y in 0..(h as usize) {
        let row = &data[y * stride..y * stride + (w as usize) * 4];
        for px in row.as_chunks::<4>().0 {
            // Cairo Format::ARgb32 is premultiplied BGRA on little-endian x86_64.
            let b = px[0] as u32;
            let g = px[1] as u32;
            let r = px[2] as u32;
            let a = px[3] as u32;
            let (ur, ug, ub) = if a == 0 {
                (0, 0, 0)
            } else if a == 255 {
                (r, g, b)
            } else {
                (
                    ((r * 255 + a / 2) / a).min(255),
                    ((g * 255 + a / 2) / a).min(255),
                    ((b * 255 + a / 2) / a).min(255),
                )
            };
            out.push((a << 24) | (ur << 16) | (ug << 8) | ub);
        }
    }
    Some(out)
}
