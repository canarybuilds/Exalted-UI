use anyhow::Result;
use cairo::{Context as CairoCtx, ImageSurface};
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
    /// Authentic Path of Exile 2 Trade site (`pathofexile2.com/trade`) search & results box theme:
    /// pure-black item boxes (`#060709`), deep obsidian panels (`#0e1013`), sharp 1px slate borders
    /// (`#262a31`), crisp `#8888ff` modifiers, `#ffff77` rares, `#0f304d` Search CTA, `#144a32` Whisper CTA.
    pub const fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,

            // Authentic Path of Exile 2 Trade pure-black & deep obsidian surfaces
            bg: (0.016, 0.018, 0.022),             // #040506 (pitch-black outer canvas)
            surface: (0.035, 0.039, 0.047),        // #090a0c (pure-black search & results box)
            surface_2: (0.082, 0.090, 0.106),      // #15171b (PoE2 Trade .filter-group-header & buttons)
            surface_subtle: (0.020, 0.022, 0.027), // #050607 (pitch-black item box & input wells)
            seg_bg: (0.024, 0.027, 0.031),         // #060708 (flat black nav bar)
            seg_on: (0.086, 0.094, 0.110),         // #16181c (active tab)
            hover: (0.118, 0.129, 0.153),          // #1e2127 (button / row hover)

            // Crisp PoE2 Trade inks (bright readable white & warm parchment-grey)
            ink: (0.918, 0.918, 0.918),   // #eaeaea
            ink_2: (0.710, 0.722, 0.745), // #b5b8be
            ink_3: (0.498, 0.518, 0.549), // #7f848c
            ink_4: (0.345, 0.365, 0.396), // #585d65

            // Crisp 1px dark steel borders (identical to PoE2 Trade gridlines)
            line: (0.141, 0.153, 0.176),       // #24272d
            line_2: (0.196, 0.212, 0.243),     // #32363e
            line_hover: (0.333, 0.459, 0.616), // #55759d

            // PoE2 Trade navy-steel blue search/whisper accent
            accent: (0.067, 0.196, 0.329),        // #113254 (authentic PoE2 Trade .search-btn)
            accent_hover: (0.102, 0.271, 0.439),  // #1a4570
            accent_strong: (0.529, 0.737, 0.969), // #87bcf7
            accent_soft: (0.055, 0.125, 0.204),   // #0e2034
            accent_line: (0.243, 0.420, 0.612),   // #3e6b9c
            cta_ink: (0.965, 0.976, 0.992),       // #f6f9fd

            // Semantic Status (classic PoE2 Trade colors)
            good: (0.314, 0.847, 0.549),        // #50d88c (online & gains)
            good_soft: (0.043, 0.129, 0.086),   // #0b2116
            good_line: (0.157, 0.443, 0.286),   // #287149
            warn: (0.878, 0.745, 0.467),        // #e0be77 (PoE2 Trade sand-gold titles & prices)
            warn_icon: (0.910, 0.722, 0.314),   // #e8b850
            warn_soft: (0.114, 0.086, 0.039),   // #1d160a
            warn_line: (0.431, 0.349, 0.180),   // #6e592e
            bad: (0.945, 0.412, 0.376),         // #f16960 (losses & deadly)
            bad_soft: (0.153, 0.055, 0.055),    // #270e0e
            bad_line: (0.490, 0.176, 0.169),    // #7d2d2b
            teal: (0.392, 0.824, 0.855),        // #64d2da
            teal_soft: (0.047, 0.133, 0.145),   // #0c2225
            violet: (0.710, 0.651, 1.000),      // #b5a6ff
            orange: (0.875, 0.506, 0.220),      // #df8138 (unique orange)

            // Exact official PoE2 Trade item-box modifier colors on pure #000000 black!
            mod_blue: (0.533, 0.533, 1.000),      // #8888ff (exact PoE explicit/implicit blue!)
            mod_fractured: (0.769, 0.667, 0.427), // #c4aa6d (fractured gold)
            mod_enchant: (0.706, 0.745, 1.000),   // #b4beff (rune / enchant)
            mod_corrupted: (0.898, 0.224, 0.200), // #e53933 (Corrupted)
            mod_tier: (0.451, 0.478, 0.525),      // #737a86 (P1 / S2 tier tags)
        }
    }

    pub const fn light() -> Self {
        Self {
            mode: ThemeMode::Light,

            bg: (0.957, 0.965, 0.976),             // #f4f6f9
            surface: (1.000, 1.000, 1.000),        // #ffffff
            surface_2: (0.937, 0.949, 0.969),      // #eff2f7
            surface_subtle: (0.969, 0.976, 0.988), // #f7f9fc
            seg_bg: (0.922, 0.933, 0.953),         // #ebeff3
            seg_on: (1.000, 1.000, 1.000),         // #ffffff
            hover: (0.933, 0.949, 0.973),          // #eef2f8

            ink: (0.078, 0.106, 0.149),   // #141b26
            ink_2: (0.345, 0.384, 0.447), // #586272
            ink_3: (0.478, 0.518, 0.576), // #7a8493
            ink_4: (0.627, 0.663, 0.718), // #a0a9b7

            line: (0.859, 0.882, 0.918),       // #dbe1ea
            line_2: (0.808, 0.843, 0.894),     // #ced7e4
            line_hover: (0.580, 0.706, 0.863), // #94b4dc

            accent: (0.106, 0.369, 0.678),        // #1b5ead
            accent_hover: (0.078, 0.306, 0.588),  // #144e96
            accent_strong: (0.078, 0.314, 0.608), // #14509b
            accent_soft: (0.914, 0.949, 0.992),   // #e9f2fd
            accent_line: (0.757, 0.831, 0.925),   // #c1d4ec
            cta_ink: (1.000, 1.000, 1.000),       // #ffffff

            good: (0.086, 0.478, 0.306),        // #167a4e
            good_soft: (0.902, 0.961, 0.933),   // #e6f5ee
            good_line: (0.690, 0.867, 0.788),   // #b0ddc9
            warn: (0.549, 0.345, 0.000),        // #8c5800
            warn_icon: (0.765, 0.525, 0.071),   // #c38612
            warn_soft: (0.996, 0.969, 0.902),   // #fef7e6
            warn_line: (0.918, 0.843, 0.659),   // #ead7a8
            bad: (0.745, 0.216, 0.133),         // #be3722
            bad_soft: (0.992, 0.925, 0.918),    // #fdecea
            bad_line: (0.937, 0.753, 0.729),    // #efc0ba
            teal: (0.055, 0.478, 0.518),        // #0e7a84
            teal_soft: (0.890, 0.961, 0.965),   // #e3f5f6
            violet: (0.412, 0.302, 0.827),      // #694dd3
            orange: (0.729, 0.322, 0.047),      // #ba520c

            mod_blue: (0.141, 0.302, 0.761),      // #244dc2
            mod_fractured: (0.549, 0.345, 0.000), // #8c5800
            mod_enchant: (0.055, 0.478, 0.518),   // #0e7a84
            mod_corrupted: (0.745, 0.216, 0.133), // #be3722
            mod_tier: (0.478, 0.518, 0.576),      // #7a8493
        }
    }

    pub const fn for_dark(dark_mode: bool) -> Self {
        if dark_mode {
            Self::dark()
        } else {
            Self::light()
        }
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

/// Crisp PoE2 Trade outer window frame: pure-black canvas, sharp 3px corners, crisp 1px border.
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
    let radius = 3.5;

    rounded_rect(cr, 1.0, 1.0, w - 2.0, h - 2.0, radius);
    cr.set_source_rgba(pal.bg.0, pal.bg.1, pal.bg.2, alpha);
    cr.fill_preserve()?;

    let bd = accent_border.unwrap_or(pal.line_2);
    cr.set_source_rgba(bd.0, bd.1, bd.2, if thick_border { 0.98 } else { 0.95 });
    cr.set_line_width(if thick_border { 1.6 } else { 1.1 });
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

/// Authentic sharp PoE2 Trade item rarity header bar (flat tinted band + crisp 1px rarity border
/// + left rarity accent stripe). Returns the high-contrast `title_ink` RGB.
pub fn draw_item_banner(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rarity: &str,
    pal: &ThemePalette,
) -> Result<Rgb> {
    let (bg, border, bar, title_ink) = pal.rarity_palette(rarity);
    rounded_rect(cr, x, y, w, h, 2.5);
    cr.set_source_rgba(bg.0, bg.1, bg.2, 0.99);
    cr.fill_preserve()?;
    cr.set_source_rgba(border.0, border.1, border.2, 0.96);
    cr.set_line_width(1.0);
    cr.stroke()?;

    // Clean sharp left rarity bar
    cr.rectangle(x + 1.0, y + 1.0, 3.0, (h - 2.0).max(6.0));
    cr.set_source_rgba(bar.0, bar.1, bar.2, 0.98);
    cr.fill()?;

    Ok(title_ink)
}

/// Crisp 1px horizontal divider hairline.
pub fn draw_divider(cr: &CairoCtx, x0: f64, x1: f64, y: f64, pal: &ThemePalette) -> Result<()> {
    cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.95);
    cr.set_line_width(1.0);
    cr.move_to(x0, y);
    cr.line_to(x1, y);
    cr.stroke()?;
    Ok(())
}

/// Official Path of Exile 2 Trade `.filter-group-header` bar across the top of a container panel.
pub fn draw_section_header(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pal: &ThemePalette,
) -> Result<()> {
    cr.rectangle(x + 1.0, y + 1.0, (w - 2.0).max(2.0), (h - 1.0).max(2.0));
    cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.99);
    cr.fill()?;
    cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.98);
    cr.set_line_width(1.0);
    cr.move_to(x + 1.0, y + h);
    cr.line_to(x + w - 1.0, y + h);
    cr.stroke()?;
    Ok(())
}

/// Official Path of Exile 2 Trade `.filter-property` joined dark-slate label cell (flush left of an input well).
pub fn draw_filter_label_cell(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pal: &ThemePalette,
) -> Result<()> {
    rounded_rect(cr, x, y, w, h, 2.0);
    cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.98);
    cr.fill_preserve()?;
    cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.96);
    cr.set_line_width(1.0);
    cr.stroke()?;
    Ok(())
}

/// Flat sharp PoE2 Trade container box (2.5px corners, crisp 1px border).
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
    let sharp_r = radius.min(3.0);
    rounded_rect(cr, x, y, w, h, sharp_r);
    cr.set_source_rgba(fill.0, fill.1, fill.2, 0.99);
    cr.fill_preserve()?;
    cr.set_source_rgba(border.0, border.1, border.2, 0.96);
    cr.set_line_width(1.0);
    cr.stroke()?;
    Ok(())
}

/// Crisp dark PoE2 Trade tab / switcher track (`radius <= 3px`).
pub fn draw_segmented_track(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
    pal: &ThemePalette,
) -> Result<()> {
    rounded_rect(cr, x, y, w, h, radius.min(3.0));
    cr.set_source_rgba(pal.seg_bg.0, pal.seg_bg.1, pal.seg_bg.2, 0.99);
    cr.fill_preserve()?;
    cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.96);
    cr.set_line_width(1.0);
    cr.stroke()?;
    Ok(())
}

/// Active tab inside the PoE2 Trade tab strip (clean raised box + crisp top gold/accent rule).
pub fn draw_segmented_active(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
    pal: &ThemePalette,
) -> Result<()> {
    rounded_rect(cr, x, y, w, h, radius.min(2.5));
    cr.set_source_rgba(pal.seg_on.0, pal.seg_on.1, pal.seg_on.2, 1.0);
    cr.fill_preserve()?;
    cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, 0.96);
    cr.set_line_width(1.0);
    cr.stroke()?;

    // Subtle PoE2 Trade top accent rule on active tab
    let bar = if pal.is_dark() { pal.warn } else { pal.accent };
    cr.set_source_rgba(bar.0, bar.1, bar.2, 0.95);
    cr.set_line_width(1.8);
    cr.move_to(x + 2.0, y + 1.0);
    cr.line_to(x + w - 2.0, y + 1.0);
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
