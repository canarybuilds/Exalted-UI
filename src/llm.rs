use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use ureq::Agent;

use crate::build_profile::{build_cached_system_prompt, BuildProfile, EquippedGearStore};
use crate::client_log::{format_character_context, CharacterSnapshot};
use crate::config::AppConfig;
use crate::ocr::{infer_slot_from_text, CapturedItemText};
use crate::parser::{format_parsed_facts_for_llm, ParsedPoe2Item};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonStatDiff {
    pub stat: String,
    pub equipped: String,
    pub candidate: String,
    pub delta: String,
    /// "better" | "worse" | "neutral"
    pub direction: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemComparison {
    pub equipped_name: String,
    pub equipped_stats: Vec<String>,
    pub candidate_name: String,
    pub candidate_stats: Vec<String>,
    /// Clear concise list of stats gained / improved if swapping (e.g., "+10% Move Speed", "+24 Eff. Life").
    #[serde(default)]
    pub gaining: Vec<String>,
    /// Clear concise list of stats LOST / lowered / missing if swapping (e.g., "-8% Lightning Res (LOST)", "-1.2 Life Regen/s", "Missing: Fire Res").
    #[serde(default)]
    pub losing: Vec<String>,
    pub diffs: Vec<ComparisonStatDiff>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemVerdict {
    /// EQUIPMENT | QUEST_ITEM | CURRENCY_OR_CRAFTING | SKILL_OR_SUPPORT_GEM | WAYSTONE_OR_TABLET | OTHER
    #[serde(default = "default_item_category")]
    pub item_category: String,
    /// UPGRADE | SIDEGRADE | CRAFTABLE | KEEP_FOR_LATER | SKIP | NOT_FOR_BUILD | IDENTIFY_FIRST | QUEST | KEEP | USE_NOW | INFO
    pub verdict: String,
    /// 1-10 for equipment; 0 for quest items / currency / gems / info / not_for_build / identify_first
    pub score: u8,
    pub slot: String,
    pub headline: String,
    pub reasons: Vec<String>,
    pub tip: String,
    /// Populated ONLY when evaluating an identified build-compatible weapon (2H Sword) or wearable armour/jewellery/flask slot!
    #[serde(default)]
    pub comparison: Option<ItemComparison>,
    /// Optional smart inline market price (populated ONLY when `show_inline_item_prices && item.identified`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_price: Option<String>,
    #[serde(default)]
    pub latency_ms: u64,
}

fn default_item_category() -> String {
    "EQUIPMENT".to_string()
}

pub struct MercuryClient {
    http: Agent,
    endpoint: String,
    model: String,
    reasoning_effort: String,
    system_prompt: String,
    profile: BuildProfile,
}

impl MercuryClient {
    pub fn new(cfg: &AppConfig, profile: &BuildProfile) -> Self {
        let http = crate::actions::http_agent_builder()
            .timeout(Duration::from_secs(cfg.mercury_timeout_s.clamp(4, 30)))
            .build();
        Self {
            http,
            endpoint: cfg.mercury_endpoint.clone(),
            model: cfg.mercury_model.clone(),
            reasoning_effort: cfg.mercury_reasoning_effort.clone(),
            system_prompt: build_cached_system_prompt(profile),
            profile: profile.clone(),
        }
    }

    pub fn build_user_prompt(
        &self,
        item: &CapturedItemText,
        character: &CharacterSnapshot,
        equipped_store: &EquippedGearStore,
        parsed_equipped: Option<&ParsedPoe2Item>,
        parsed_candidate: &ParsedPoe2Item,
        rust_comparison: Option<&ItemComparison>,
    ) -> String {
        let inferred_slot = if parsed_candidate.slot != "Equipment" && parsed_candidate.slot != "Unknown" {
            parsed_candidate.slot.clone()
        } else {
            infer_slot_from_text(&item.primary_text)
        };
        let mut msg = format_character_context(character, equipped_store, &inferred_slot);

        msg.push('\n');
        msg.push_str(&format_parsed_facts_for_llm(
            parsed_equipped,
            parsed_candidate,
            rust_comparison,
        ));

        if let Some(ref cmp) = item.comparison_text {
            if item.comparison_is_equipped {
                msg.push_str("\n## RAW EQUIPPED TOOLTIP TEXT (FOR EXTRA CONTEXT ONLY)\n");
            } else {
                msg.push_str("\n## RAW SECOND TOOLTIP TEXT\n");
            }
            msg.push_str(cmp);
            msg.push('\n');
        }

        msg.push_str("\n## RAW HIGHLIGHTED ITEM TEXT (FOR EXTRA CONTEXT ONLY)\n");
        msg.push_str(&item.primary_text);
        msg.push('\n');

        msg.push_str("\nRULES: Trust the DETERMINISTIC RUST PARSER OUTPUT above 100% — NEVER contradict its numbers or invent missing stats (e.g., never claim 'no charm slot' if both belts have 1 Charm Slot!). Return ONLY the short strategic build verdict, score, headline, reasons, and tip.");
        msg
    }

    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_item(
        &self,
        api_key: &str,
        item: &CapturedItemText,
        character: &CharacterSnapshot,
        equipped_store: &EquippedGearStore,
        parsed_equipped: Option<&ParsedPoe2Item>,
        parsed_candidate: &ParsedPoe2Item,
        rust_comparison: Option<ItemComparison>,
    ) -> Result<ItemVerdict> {
        let ep = self.endpoint.trim();
        let is_secure_or_local = ep.starts_with("https://")
            || ep.starts_with("http://127.0.0.1")
            || ep.starts_with("http://localhost");
        if !is_secure_or_local {
            return Err(anyhow!(
                "refused to send API key to insecure non-HTTPS endpoint"
            ));
        }
        let t0 = Instant::now();
        let user_prompt = self.build_user_prompt(
            item,
            character,
            equipped_store,
            parsed_equipped,
            parsed_candidate,
            rust_comparison.as_ref(),
        );

        // Mercury 2 ONLY returns the short strategic judgment (~70 tokens -> super fast ~600-900ms!).
        // Rust's exact deterministic `ItemComparison` is attached directly — ZERO stat hallucination!
        let schema = json!({
            "name": "Poe2ItemVerdict",
            "strict": true,
            "schema": {
                "type": "object",
                "properties": {
                    "item_category": {
                        "type": "string",
                        "enum": [
                            "EQUIPMENT",
                            "QUEST_ITEM",
                            "CURRENCY_OR_CRAFTING",
                            "SKILL_OR_SUPPORT_GEM",
                            "WAYSTONE_OR_TABLET",
                            "OTHER"
                        ]
                    },
                    "verdict": {
                        "type": "string",
                        "enum": [
                            "UPGRADE",
                            "SIDEGRADE",
                            "CRAFTABLE",
                            "KEEP_FOR_LATER",
                            "SKIP",
                            "NOT_FOR_BUILD",
                            "IDENTIFY_FIRST",
                            "QUEST",
                            "KEEP",
                            "USE_NOW",
                            "INFO"
                        ]
                    },
                    "score": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 10
                    },
                    "slot": {
                        "type": "string"
                    },
                    "headline": {
                        "type": "string"
                    },
                    "reasons": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 2,
                        "maxItems": 4
                    },
                    "tip": {
                        "type": "string"
                    }
                },
                "required": ["item_category", "verdict", "score", "slot", "headline", "reasons", "tip"],
                "additionalProperties": false
            }
        });

        let payload = json!({
            "model": self.model,
            "messages": [
                { "role": "system", "content": self.system_prompt },
                { "role": "user", "content": user_prompt }
            ],
            "reasoning_effort": self.reasoning_effort,
            "temperature": 0.2,
            "max_tokens": 700,
            "response_format": {
                "type": "json_schema",
                "json_schema": schema
            }
        });

        let body_text = match self
            .http
            .post(&self.endpoint)
            .set("Authorization", &format!("Bearer {api_key}"))
            .set("Content-Type", "application/json")
            .send_json(&payload)
        {
            Ok(resp) => resp.into_string().unwrap_or_default(),
            Err(ureq::Error::Status(code, resp)) => {
                let text = resp.into_string().unwrap_or_default();
                let short = text.chars().take(240).collect::<String>();
                return Err(anyhow!("AI advisor API returned HTTP {code}: {short}"));
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(anyhow!("failed connecting to AI advisor API: {t}"));
            }
        };

        let root: Value = serde_json::from_str(&body_text)
            .context("AI advisor returned invalid JSON wrapper")?;
        let content = root
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("AI advisor response missing choices[0].message.content"))?;

        let mut verdict = parse_verdict_json(content)?;

        // Enforce deterministic Rust guardrails & attach Rust's 100%-exact comparison object!
        if parsed_candidate
            .build_incompatibility_reason_for(&self.profile)
            .is_some()
        {
            verdict.verdict = "NOT_FOR_BUILD".to_string();
            verdict.score = 0;
            verdict.comparison = None;
        } else if !parsed_candidate.identified
            && parsed_candidate.category == crate::parser::ItemCategory::Equipment
        {
            verdict.verdict = "IDENTIFY_FIRST".to_string();
            verdict.score = 0;
            verdict.comparison = None;
        } else {
            // For ANY wearable equipment (including ES/Evasion armour like Circlets or Robes),
            // ALWAYS display the side-by-side comparison and never lock behind NOT_FOR_BUILD!
            if rust_comparison.is_some() && verdict.verdict.eq_ignore_ascii_case("NOT_FOR_BUILD") {
                verdict.verdict = "SKIP".to_string();
                if verdict.score == 0 {
                    verdict.score = 3;
                }
            }
            verdict.comparison = rust_comparison;
        }
        verdict.latency_ms = t0.elapsed().as_millis() as u64;
        Ok(verdict)
    }
}

pub fn parse_verdict_json(content: &str) -> Result<ItemVerdict> {
    let trimmed = content.trim();
    if let Ok(v) = serde_json::from_str::<ItemVerdict>(trimmed) {
        return Ok(v);
    }
    // Strip optional ```json ... ``` wrapper if a provider returns fenced JSON.
    let stripped = trimmed
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    if let Ok(v) = serde_json::from_str::<ItemVerdict>(stripped) {
        return Ok(v);
    }
    // Extract first {...} object fallback.
    if let (Some(start), Some(end)) = (stripped.find('{'), stripped.rfind('}')) {
        if end > start {
            if let Ok(v) = serde_json::from_str::<ItemVerdict>(&stripped[start..=end]) {
                return Ok(v);
            }
        }
    }
    Err(anyhow!("could not parse AI advisor JSON verdict"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clean_and_fenced_verdict_json() {
        let raw = r#"```json
{"verdict":"UPGRADE","score":9,"slot":"Boots","headline":"Huge Act 1 upgrade — Move Speed + 44 eff. Life","reasons":["+12 STR (= +24 Life) + 20 flat Life = +44 effective Life","+18% Fire Res = +36% total ele res once Coal Stoker online","+10% Movement Speed is mandatory for Warrior leveling"],"tip":"Equip immediately; save a Desert Rune if it has a socket."}
```"#;
        let v = parse_verdict_json(raw).unwrap();
        assert_eq!(v.verdict, "UPGRADE");
        assert_eq!(v.score, 9);
        assert_eq!(v.reasons.len(), 3);
    }
}
