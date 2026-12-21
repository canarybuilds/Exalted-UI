use anyhow::{anyhow, Context, Result};
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Instant;

use crate::capture::{detect_tooltips, prep_tooltip_for_ocr, Rect, RgbFrame, TooltipCrop};
use crate::config::{debug_dir, ensure_dirs};

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CapturedItemText {
    /// The highlighted/candidate item to evaluate (NEVER the Equipped comparison tooltip!).
    pub primary_text: String,
    /// When PoE2's built-in Compare shows 2 tooltips side-by-side, this holds the EQUIPPED item!
    pub comparison_text: Option<String>,
    pub rarity_hint: Option<String>,
    pub comparison_rarity_hint: Option<String>,
    pub is_unidentified: bool,
    pub comparison_is_equipped: bool,
    pub source: &'static str,
    pub tooltip_boxes: usize,
    pub tooltip_rect: Option<Rect>,
    pub ocr_ms: u64,
}

pub fn has_equipped_tag(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.lines().any(|line| {
        let t = line.trim();
        t == "equipped"
            || t.starts_with("equipped ")
            || t.ends_with(" equipped")
            || t.contains("equipped")
    })
}

pub fn detect_unidentified(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("unidentified")
        || lower.contains("unidentifled")
        || lower.contains("unidentif")
}

/// Pipe a grayscale buffer as raw binary PGM (P5) straight into Tesseract 5 stdin -> stdout.
/// Zero disk I/O, ~120-250ms per cropped tooltip!
pub fn tesseract_pgm(width: u32, height: u32, gray: &[u8]) -> Result<String> {
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout", "--psm", "6", "--oem", "1", "-l", "eng"])
        .env("OMP_THREAD_LIMIT", "2")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed spawning tesseract — is tesseract-ocr installed?")?;

    {
        let stdin = child
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow!("failed opening tesseract stdin"))?;
        write!(stdin, "P5\n{} {}\n255\n", width, height)?;
        stdin.write_all(gray)?;
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(anyhow!("tesseract exited with status {}", output.status));
    }
    let raw = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(clean_ocr_text(&raw))
}

pub fn clean_ocr_text(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Drop single-character stray border artifacts (|, _, ~, etc.).
        if trimmed.len() == 1 && !trimmed.chars().next().unwrap().is_alphanumeric() {
            continue;
        }
        // Collapse repeated spaces.
        let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
        lines.push(collapsed);
    }
    lines.join("\n")
}

/// Score how strongly OCR text looks like a real Path of Exile 2 item tooltip (0 = not an item).
/// Explicitly rejects top-right Minimap / Quest Tracker HUD text ("Clearfell Encampment", etc.).
pub fn poe2_item_text_score(text: &str) -> u32 {
    let lower = text.to_lowercase();
    if lower.len() < 16 || lower.lines().count() < 2 {
        return 0;
    }

    // Strong item-only markers that NEVER appear on the minimap or quest tracker HUD.
    let strong = [
        "item level",
        "item class:",
        "rarity:",
        "physical damage",
        "elemental damage",
        "attacks per second",
        "critical hit",
        "critical strike",
        "requires level",
        "requires:",
        "armour:",
        "evasion:",
        "energy shield:",
        "block chance",
        "maximum life",
        "maximum mana",
        "fire resistance",
        "cold resistance",
        "lightning resistance",
        "chaos resistance",
        "movement speed",
        "attack speed",
        "to strength",
        "to dexterity",
        "to intelligence",
        "life regeneration",
        "mana regeneration",
        "stack size",
        "quest item",
        "cannot be dropped",
        "cannot be traded",
        "unidentified",
        "corrupted",
        "uncut skill gem",
        "uncut support gem",
        "uncut spirit gem",
        "life flask",
        "mana flask",
        "equipped",
        "body armour",
        "two hand sword",
        "one hand sword",
        "two hand mace",
        "one hand mace",
        "two hand axe",
        "one hand axe",
        "quarterstaff",
        "shortbow",
        "crossbow",
        "waystone",
        "soul core",
        "identifies an item",
        "scroll of wisdom",
    ];
    let medium = [
        "requires",
        "armour",
        "evasion",
        "energy shield",
        "resistance",
        "strength",
        "dexterity",
        "intelligence",
        "increased",
        "adds ",
        "gain ",
        "leech",
        "spirit",
        "quality",
        "socket",
        "rune",
        "charm",
        "flask",
        "sword",
        "mace",
        "axe",
        "bow",
        "dagger",
        "claw",
        "spear",
        "flail",
        "wand",
        "staff",
        "sceptre",
        "quiver",
        "focus",
        "buckler",
        "shield",
        "helm",
        "boots",
        "greaves",
        "gloves",
        "gauntlets",
        "belt",
        "ring",
        "amulet",
        "talisman",
        "orb of ",
        "shard",
        "essence",
        "tablet",
        "skill gem",
        "support gem",
    ];

    let strong_hits = strong.iter().filter(|&&kw| lower.contains(kw)).count() as u32;
    let med_hits = medium.iter().filter(|&&kw| lower.contains(kw)).count() as u32;
    let stat_sign_lines = lower
        .lines()
        .filter(|l| {
            let t = l.trim();
            t.starts_with('+') || t.contains('%')
        })
        .count() as u32;

    // Reject HUD minimap / zone header / quest tracker text when there are NO strong item markers!
    let looks_like_hud = (lower.contains("encampment")
        || lower.contains("monster level")
        || lower.contains("talk to ")
        || lower.contains("travel to "))
        && strong_hits == 0;
    if looks_like_hud {
        return 0;
    }

    if strong_hits >= 1 {
        strong_hits * 10 + med_hits * 2 + stat_sign_lines.min(5)
    } else if med_hits >= 2 || (med_hits >= 1 && stat_sign_lines >= 1) {
        med_hits * 2 + stat_sign_lines.min(5)
    } else {
        0
    }
}

/// Heuristic check: does this OCR text look like an actual Path of Exile 2 item tooltip?
#[cfg(test)]
pub fn looks_like_poe2_item(text: &str) -> bool {
    poe2_item_text_score(text) > 0
}

/// Guess the gear slot from item tooltip text (used for matching saved equipped gear).
pub fn infer_slot_from_text(text: &str) -> String {
    let lower = text.to_lowercase();
    let checks: &[(&[&str], &str)] = &[
        (&["two hand sword", "two-hand sword", "greatsword", "broad sword", "longsword", "sword"], "Weapon"),
        (&["two hand mace", "two-hand mace", "one hand mace", "greatclub", "maul", "mace", "hammer", "club"], "Weapon"),
        (&["two hand axe", "one hand axe", "quarterstaff", "bow", "crossbow", "wand", "staff", "sceptre", "spear", "flail"], "Weapon"),
        (&["body armour", "chest", "cuirass", "plate", "mail", "vestments", "coat", "brigandine", "raiment", "robe", "garb", "jacket", "doublet"], "Body Armour"),
        (&["helmet", "helm", "hood", "crown", "cap", "mask", "circlet", "bascinet", "sallet", "greathelm"], "Helm"),
        (&["gloves", "gauntlets", "mitts", "bracers", "wraps"], "Gloves"),
        (&["boots", "greaves", "shoes", "slippers", "sabatons", "leggings"], "Boots"),
        (&["belt", "sash", "strap", "girdle"], "Belt"),
        (&["amulet", "talisman", "pendant"], "Amulet"),
        (&["ring"], "Ring"),
        (&["shield", "buckler", "focus", "quiver"], "Shield / Offhand"),
        (&["life flask", "mana flask", "flask"], "Flask"),
        (&["charm"], "Charm"),
    ];
    for (needles, slot) in checks {
        if needles.iter().any(|n| lower.contains(n)) {
            return (*slot).to_string();
        }
    }
    "Unknown".to_string()
}

/// Compute the union bounding box of detected tooltips (handles 1 tooltip or 2 side-by-side).
pub fn union_tooltip_rect(crops: &[TooltipCrop]) -> Option<Rect> {
    let first = crops.first()?;
    let mut x0 = first.rect.x;
    let mut y0 = first.rect.y;
    let mut x1 = first.rect.x + first.rect.w;
    let mut y1 = first.rect.y + first.rect.h;
    for c in &crops[1..] {
        x0 = x0.min(c.rect.x);
        y0 = y0.min(c.rect.y);
        x1 = x1.max(c.rect.x + c.rect.w);
        y1 = y1.max(c.rect.y + c.rect.h);
    }
    Some(Rect {
        x: x0,
        y: y0,
        w: x1.saturating_sub(x0),
        h: y1.saturating_sub(y0),
    })
}

/// Run parallel OCR on already-detected tooltip crops (so caller can anchor the "Analyzing..."
/// overlay right beside the item BEFORE OCR finishes!).
pub fn ocr_detected_crops(
    frame: &RgbFrame,
    crops: &[TooltipCrop],
    save_debug: bool,
) -> Result<Option<CapturedItemText>> {
    let t0 = Instant::now();
    if save_debug {
        for (i, c) in crops.iter().enumerate() {
            eprintln!(
                "[ocr] candidate #{i}: rect=({},{}, {}x{}) score={:.2}",
                c.rect.x, c.rect.y, c.rect.w, c.rect.h, c.score
            );
        }
        let _ = save_debug_crops(crops);
    }

    // 1) OCR detected candidate tooltip boxes in parallel.
    if !crops.is_empty() {
        let results: Vec<(Rect, Option<&'static str>, String)> = thread::scope(|scope| {
            let handles: Vec<_> = crops
                .iter()
                .map(|crop| {
                    let rect = crop.rect;
                    let rarity = crop.rarity_hint;
                    scope.spawn(move || {
                        let txt =
                            tesseract_pgm(crop.width, crop.height, &crop.gray).unwrap_or_default();
                        (rect, rarity, txt)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or((Rect { x: 0, y: 0, w: 0, h: 0 }, None, String::new()))
                })
                .collect()
        });

        let mut valid: Vec<(Rect, Option<&'static str>, String, u32)> = results
            .into_iter()
            .filter_map(|(r, rar, t)| {
                let sc = poe2_item_text_score(&t);
                if sc > 0 { Some((r, rar, t, sc)) } else { None }
            })
            .collect();

        if !valid.is_empty() {
            // Sort by item-richness score descending so real item tooltips ALWAYS outrank any stray UI!
            valid.sort_by_key(|(_, _, _, sc)| std::cmp::Reverse(*sc));
            // Keep at most 2 valid item tooltips (candidate + side-by-side EQUIPPED comparison).
            valid.truncate(2);
            // Re-order left-to-right for deterministic placement.
            valid.sort_by_key(|(r, _, _, _)| r.x);
            let valid_rects: Vec<TooltipCrop> = valid
                .iter()
                .map(|(r, rar, _, _)| TooltipCrop {
                    rect: *r,
                    width: 0,
                    height: 0,
                    gray: Vec::new(),
                    score: 0.0,
                    rarity_hint: *rar,
                })
                .collect();
            let tooltip_rect = union_tooltip_rect(&valid_rects);

            // CRITICAL: When 2 tooltips are visible side-by-side (PoE2 built-in Compare!),
            // detect which one says "EQUIPPED" and place THAT in comparison_text, while placing
            // the OTHER tooltip (the candidate item in inventory/ground) in primary_text!
            let (primary_rar, primary, mut cmp_rar, mut comparison, mut cmp_is_equipped) = if valid.len() == 2 {
                let first_eq = has_equipped_tag(&valid[0].2);
                let second_eq = has_equipped_tag(&valid[1].2);
                if first_eq && !second_eq {
                    (
                        valid[1].1,
                        valid[1].2.clone(),
                        valid[0].1,
                        Some(valid[0].2.clone()),
                        true,
                    )
                } else if second_eq && !first_eq {
                    (
                        valid[0].1,
                        valid[0].2.clone(),
                        valid[1].1,
                        Some(valid[1].2.clone()),
                        true,
                    )
                } else if valid[1].3 > valid[0].3 {
                    (
                        valid[1].1,
                        valid[1].2.clone(),
                        valid[0].1,
                        Some(valid[0].2.clone()),
                        false,
                    )
                } else {
                    (
                        valid[0].1,
                        valid[0].2.clone(),
                        valid[1].1,
                        Some(valid[1].2.clone()),
                        false,
                    )
                }
            } else {
                (valid[0].1, valid[0].2.clone(), None, None, false)
            };

            // CRITICAL FOR POE2 VENDOR + CHARACTER SHEET & COMPARE LAYOUTS:
            // If we found ONLY 1 item tooltip (and it is NOT already the Equipped item),
            // probe the opposite side of the window where PoE2 renders the EQUIPPED Compare tooltip
            // (e.g., right character panel x=65%..100%, y=12%..76% when browsing a vendor on the left!).
            if comparison.is_none() && !has_equipped_tag(&primary) {
                let prim_rect = valid[0].0;
                if let Some((eq_rar, eq_txt)) = probe_opposite_equipped_tooltip(frame, prim_rect) {
                    cmp_rar = eq_rar;
                    comparison = Some(eq_txt);
                    cmp_is_equipped = true;
                }
            }

            let is_unidentified = detect_unidentified(&primary);

            if save_debug {
                let _ = save_debug_text(&primary, comparison.as_deref());
            }

            return Ok(Some(CapturedItemText {
                primary_text: primary,
                comparison_text: comparison,
                rarity_hint: primary_rar.map(|s| s.to_string()),
                comparison_rarity_hint: cmp_rar.map(|s| s.to_string()),
                is_unidentified,
                comparison_is_equipped: cmp_is_equipped,
                source: "tooltip-ocr",
                tooltip_boxes: crops.len(),
                tooltip_rect,
                ocr_ms: t0.elapsed().as_millis() as u64,
            }));
        }
    }

    // 2) Generously overlapping fallback bands (300px+ overlap so NO tooltip is ever cut in half!)
    //    AND tighten each matching band's rect vertically around its dark-box bright text so the
    //    overlay anchors cleanly beside the actual item (never stuck at top y=87!).
    let fw = frame.width;
    let fh = frame.height;
    let band_y = fh / 16;
    let band_h = (fh * 14) / 16;
    let fallback_bands = [
        // Right side (inventory candidate tooltip)
        Rect {
            x: (fw * 62) / 100,
            y: band_y,
            w: fw - (fw * 62) / 100,
            h: band_h,
        },
        // Center-right (inventory equipped compare tooltip)
        Rect {
            x: (fw * 38) / 100,
            y: band_y,
            w: (fw * 36) / 100,
            h: band_h,
        },
        // Center-left (ground loot / central compare)
        Rect {
            x: (fw * 18) / 100,
            y: band_y,
            w: (fw * 36) / 100,
            h: band_h,
        },
        // Far-left (vendor / stash tooltip)
        Rect {
            x: 0,
            y: band_y,
            w: (fw * 36) / 100,
            h: band_h,
        },
    ];

    let fb_results: Vec<(Rect, String)> = thread::scope(|scope| {
        let handles: Vec<_> = fallback_bands
            .iter()
            .map(|&r| {
                scope.spawn(move || {
                    let (pw, ph, gray) = prep_tooltip_for_ocr(frame, r);
                    let txt = tesseract_pgm(pw, ph, &gray).unwrap_or_default();
                    let tight = tighten_rect_to_dark_text(frame, r);
                    (tight, txt)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or((Rect { x: 0, y: 0, w: 0, h: 0 }, String::new()))
            })
            .collect()
    });

    let mut fb_valid: Vec<(Rect, String, u32)> = fb_results
        .into_iter()
        .filter_map(|(r, t)| {
            let sc = poe2_item_text_score(&t);
            if sc > 0 { Some((r, t, sc)) } else { None }
        })
        .collect();

    if fb_valid.is_empty() {
        return Ok(None);
    }

    // Separate equipped vs candidate if 2 overlapping columns both caught tooltips!
    let (best_rect, primary, comparison, cmp_is_equipped) = if fb_valid.len() >= 2 {
        let eq_idx = fb_valid.iter().position(|(_, t, _)| has_equipped_tag(t));
        if let Some(ei) = eq_idx {
            let (eq_r, eq_t, _) = fb_valid.remove(ei);
            fb_valid.sort_by_key(|(_, _, sc)| std::cmp::Reverse(*sc));
            let (cand_r, cand_t, _) = fb_valid.remove(0);
            let x0 = eq_r.x.min(cand_r.x);
            let y0 = eq_r.y.min(cand_r.y);
            let x1 = (eq_r.x + eq_r.w).max(cand_r.x + cand_r.w);
            let y1 = (eq_r.y + eq_r.h).max(cand_r.y + cand_r.h);
            (
                Rect {
                    x: x0,
                    y: y0,
                    w: x1 - x0,
                    h: y1 - y0,
                },
                cand_t,
                Some(eq_t),
                true,
            )
        } else {
            fb_valid.sort_by_key(|(_, _, sc)| std::cmp::Reverse(*sc));
            let (r, t, _) = fb_valid.remove(0);
            (r, t, None, false)
        }
    } else {
        let (r, t, _) = fb_valid.remove(0);
        (r, t, None, false)
    };

    if save_debug {
        let _ = save_debug_text(&primary, comparison.as_deref());
    }

    let is_unidentified = detect_unidentified(&primary);
    Ok(Some(CapturedItemText {
        primary_text: primary,
        comparison_text: comparison,
        rarity_hint: None,
        comparison_rarity_hint: None,
        is_unidentified,
        comparison_is_equipped: cmp_is_equipped,
        source: "tooltip-ocr-fallback",
        tooltip_boxes: 1,
        tooltip_rect: Some(best_rect),
        ocr_ms: t0.elapsed().as_millis() as u64,
    }))
}

/// When only the highlighted candidate tooltip was found by box detection, probe the opposite
/// region where PoE2 places the live EQUIPPED comparison tooltip (e.g., over the right Character
/// panel when browsing a Vendor/Stash on the left, or to the left of Inventory tooltips on the right).
fn probe_opposite_equipped_tooltip(
    frame: &RgbFrame,
    primary_rect: Rect,
) -> Option<(Option<&'static str>, String)> {
    let fw = frame.width;
    let fh = frame.height;
    let prim_center_x = primary_rect.x + primary_rect.w / 2;

    let probe = if prim_center_x < (fw * 60) / 100 {
        // Candidate is on left/center (e.g. Vendor or Ground) -> Equipped tooltip renders over
        // the right Character panel (x=66%..100%, y=12%..76%)!
        Rect {
            x: (fw * 66) / 100,
            y: (fh * 12) / 100,
            w: fw - (fw * 66) / 100,
            h: (fh * 64) / 100,
        }
    } else {
        // Candidate is on far-right Inventory -> Equipped compare renders immediately to its left!
        Rect {
            x: (fw * 32) / 100,
            y: (fh * 12) / 100,
            w: (fw * 38) / 100,
            h: (fh * 74) / 100,
        }
    };

    let (pw, ph, gray) = prep_tooltip_for_ocr(frame, probe);
    let txt = tesseract_pgm(pw, ph, &gray).ok()?;
    if has_equipped_tag(&txt) && poe2_item_text_score(&txt) > 0 {
        let tight = tighten_rect_to_dark_text(frame, probe);
        let rar = crate::capture::detect_header_rarity(frame, tight);
        Some((rar, txt))
    } else {
        None
    }
}

/// Tighten a fallback band vertically/horizontally to the actual dark-background text cluster
/// inside it so the overlay anchors right beside the item instead of pinning to the top of the screen.
fn tighten_rect_to_dark_text(frame: &RgbFrame, band: Rect) -> Rect {
    let fw = frame.width as usize;
    let x0 = band.x as usize;
    let y0 = band.y as usize;
    let x1 = (band.x + band.w).min(frame.width) as usize;
    let y1 = (band.y + band.h).min(frame.height) as usize;
    const STEP: usize = 8;

    let mut min_x = x1;
    let mut max_x = x0;
    let mut min_y = y1;
    let mut max_y = y0;
    let mut hits = 0usize;

    let mut y = y0;
    while y + 4 < y1 {
        let mut row_hits = 0usize;
        let mut row_min_x = x1;
        let mut row_max_x = x0;
        let mut x = x0;
        while x + 4 < x1 {
            let mut dark = 0u8;
            let mut bright = 0u8;
            for dy in 0..4 {
                let off = ((y + dy) * fw + x) * 3;
                for dx in 0..4 {
                    let i = off + dx * 3;
                    if i + 2 >= frame.rgb.len() {
                        continue;
                    }
                    let vm = frame.rgb[i].max(frame.rgb[i + 1]).max(frame.rgb[i + 2]);
                    if vm <= 42 {
                        dark += 1;
                    } else if vm >= 115 {
                        bright += 1;
                    }
                }
            }
            if dark >= 4 && bright >= 1 {
                row_hits += 1;
                row_min_x = row_min_x.min(x);
                row_max_x = row_max_x.max(x + 4);
            }
            x += STEP;
        }
        if row_hits >= 3 {
            min_y = min_y.min(y);
            max_y = max_y.max(y + 4);
            min_x = min_x.min(row_min_x);
            max_x = max_x.max(row_max_x);
            hits += row_hits;
        }
        y += STEP;
    }

    if hits >= 20 && max_x > min_x + 120 && max_y > min_y + 60 {
        let tx = min_x.saturating_sub(24) as u32;
        let ty = min_y.saturating_sub(32) as u32;
        let tx1 = (max_x + 24).min(frame.width as usize) as u32;
        let ty1 = (max_y + 24).min(frame.height as usize) as u32;
        Rect {
            x: tx,
            y: ty,
            w: tx1.saturating_sub(tx),
            h: ty1.saturating_sub(ty),
        }
    } else {
        band
    }
}

/// Extract any visible on-screen `EQUIPPED` comparison tooltip from an already-captured frame
/// (used when the candidate item came 100%-exact from EE2 `Ctrl+C` clipboard, and we also want
/// to grab a live on-screen EQUIPPED compare tooltip if that slot isn't saved via clipboard yet).
pub fn find_equipped_tooltip_in_frame(
    frame: &RgbFrame,
    crops: &[TooltipCrop],
) -> Option<(Option<&'static str>, String)> {
    // 1) Check detected tooltip boxes first (fast parallel OCR).
    if !crops.is_empty() {
        let results: Vec<(Option<&'static str>, String)> = thread::scope(|scope| {
            let handles: Vec<_> = crops
                .iter()
                .map(|crop| {
                    let rarity = crop.rarity_hint;
                    scope.spawn(move || {
                        let txt =
                            tesseract_pgm(crop.width, crop.height, &crop.gray).unwrap_or_default();
                        (rarity, txt)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or((None, String::new())))
                .collect()
        });
        for (rar, txt) in results {
            if has_equipped_tag(&txt) && poe2_item_text_score(&txt) > 0 {
                return Some((rar, txt));
            }
        }
        // 2) Probe opposite side of the first detected tooltip (Vendor + Character sheet layout).
        if let Some(first) = crops.first() {
            if let Some(found) = probe_opposite_equipped_tooltip(frame, first.rect) {
                return Some(found);
            }
        }
    }
    None
}

/// Run full instant tooltip detection + parallel OCR on a captured PoE2 window frame.
pub fn extract_item_from_frame(
    frame: &RgbFrame,
    save_debug: bool,
) -> Result<Option<CapturedItemText>> {
    let crops: Vec<TooltipCrop> = detect_tooltips(frame);
    ocr_detected_crops(frame, &crops, save_debug)
}

fn save_debug_crops(crops: &[TooltipCrop]) -> Result<()> {
    ensure_dirs()?;
    let dir = debug_dir();
    fs::create_dir_all(&dir)?;
    for (idx, crop) in crops.iter().enumerate() {
        let path = dir.join(format!("last_tooltip_{idx}.pgm"));
        let mut f = fs::File::create(path)?;
        write!(f, "P5\n{} {}\n255\n", crop.width, crop.height)?;
        f.write_all(&crop.gray)?;
    }
    Ok(())
}

fn save_debug_text(primary: &str, comparison: Option<&str>) -> Result<()> {
    ensure_dirs()?;
    let dir = debug_dir();
    fs::create_dir_all(&dir)?;
    let mut body = format!("=== PRIMARY ===\n{primary}\n");
    if let Some(cmp) = comparison {
        body.push_str(&format!("\n=== COMPARISON ===\n{cmp}\n"));
    }
    fs::write(dir.join("last_ocr.txt"), body)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_poe2_item_text_and_infers_slot() {
        let sample = "\
Rusted Greatclub
Two Hand Mace
Physical Damage: 18-32
Attacks per Second: 1.15
Requires Level 4, 14 Str
+12 to Strength
+24 to Maximum Life
+18% to Fire Resistance";
        assert!(looks_like_poe2_item(sample));
        assert_eq!(infer_slot_from_text(sample), "Weapon");
        assert!(!looks_like_poe2_item("Hello world"));
    }

    #[test]
    fn rejects_minimap_and_quest_tracker_hud() {
        let hud = "Clearfell Encampment\nTravel to Grelwood\nTalk to Renly in the Encampment";
        assert!(!looks_like_poe2_item(hud), "HUD quest tracker must NEVER be mistaken for an item");

        let real_quest_item = "Runed Girdle\nQuest Item\nCannot be dropped or traded";
        assert!(looks_like_poe2_item(real_quest_item), "real quest item must still pass");
    }

    #[test]
    fn infers_boots_and_body_armour() {
        assert_eq!(infer_slot_from_text("Iron Greaves\nArmour: 32\n+15% increased Movement Speed"), "Boots");
        assert_eq!(infer_slot_from_text("Chain Mail\nBody Armour\nArmour: 84"), "Body Armour");
    }
}
