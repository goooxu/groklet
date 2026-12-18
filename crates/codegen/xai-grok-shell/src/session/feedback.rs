//! Session signals are checked against tiered criteria, and probability sampling keeps requests rare enough not to overwhelm users.

use serde::{Deserialize, Serialize};

use super::signals::SessionSignals;
use crate::util::probabilistic_sample;

pub use prod_mc_cli_chat_proxy_types::feedback_types::{
    FeedbackHeuristicsConfig, FeedbackMode, TierConfig,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackTier {
    /// Sustained engagement without issues (0.05% sample rate)
    Tier1,
    /// Complex session with some friction (0.02% sample rate)
    Tier2,
    /// Recovery from issues or session end (0.01% sample rate)
    Tier3,
}

impl FeedbackTier {
    pub fn trigger_type(&self) -> &'static str {
        match self {
            FeedbackTier::Tier1 => "tier1_engagement",
            FeedbackTier::Tier2 => "tier2_complex_recovery",
            FeedbackTier::Tier3 => "tier3_friction_recovery",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerCondition {
    pub tier: FeedbackTier,
    /// Specific condition that was met (e.g., "turns >= 10 AND tool_calls >= 5 AND compactions >= 2 AND cancellations == 0")
    pub condition: String,
    pub signal_snapshot: TriggerSignalSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerSignalSnapshot {
    pub turn_count: u32,
    pub tool_calls_count: u32,
    pub compactions_count: u32,
    pub errors_count: u32,
    pub cancellations_count: u32,
    pub has_reverted: bool,
}

impl TriggerCondition {
    pub fn tier1(signals: &SessionSignals) -> Self {
        Self {
            tier: FeedbackTier::Tier1,
            condition:
                "turns >= 10 AND tool_calls >= 5 AND compactions >= 2 AND cancellations == 0"
                    .to_string(),
            signal_snapshot: TriggerSignalSnapshot::from_signals(signals),
        }
    }

    pub fn tier2(signals: &SessionSignals) -> Self {
        Self {
            tier: FeedbackTier::Tier2,
            condition: "turns >= 15 AND tool_calls >= 10 AND compactions >= 3 AND errors >= 1"
                .to_string(),
            signal_snapshot: TriggerSignalSnapshot::from_signals(signals),
        }
    }

    pub fn tier3(signals: &SessionSignals, had_cancellation: bool, had_revert: bool) -> Self {
        let recovery_condition = if had_cancellation && had_revert {
            "(cancellations > 0 OR has_reverted)"
        } else if had_cancellation {
            "cancellations > 0"
        } else {
            "has_reverted"
        };

        Self {
            tier: FeedbackTier::Tier3,
            condition: format!("turns >= 20 AND {}", recovery_condition),
            signal_snapshot: TriggerSignalSnapshot::from_signals(signals),
        }
    }

    pub fn trigger_reason(&self) -> String {
        let snapshot = &self.signal_snapshot;
        match self.tier {
            FeedbackTier::Tier1 => format!(
                "Tier 1: Sustained engagement (turns={}, tools={}, compactions={}, no cancellations)",
                snapshot.turn_count, snapshot.tool_calls_count, snapshot.compactions_count
            ),
            FeedbackTier::Tier2 => format!(
                "Tier 2: Complex session with errors (turns={}, tools={}, compactions={}, errors={})",
                snapshot.turn_count,
                snapshot.tool_calls_count,
                snapshot.compactions_count,
                snapshot.errors_count
            ),
            FeedbackTier::Tier3 => format!(
                "Tier 3: Recovery from friction (turns={}, cancellations={}, reverted={})",
                snapshot.turn_count, snapshot.cancellations_count, snapshot.has_reverted
            ),
        }
    }
}

impl TriggerSignalSnapshot {
    pub(crate) fn from_signals(signals: &SessionSignals) -> Self {
        Self {
            turn_count: signals.turn_count,
            tool_calls_count: signals.tool_call_count,
            compactions_count: signals.compaction_count,
            errors_count: signals.error_count,
            cancellations_count: signals.cancellation_count,
            has_reverted: signals.has_reverted,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FeedbackEvaluation {
    /// The trigger condition if criteria were met
    pub trigger_condition: Option<TriggerCondition>,
    /// Whether feedback should actually be requested (after sampling)
    pub should_request: bool,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct FeedbackHeuristics {
    /// Whether feedback collection is globally enabled
    enabled: bool,

    cooldown_seconds: u64,
    max_requests_per_session: u32,

    /// Tier 1 configuration
    tier1_enabled: bool,
    tier1_sample_rate: f64,
    tier1_min_turns: u32,
    tier1_min_tool_calls: u32,
    tier1_min_compactions: u32,
    tier1_no_cancellations: bool,
    tier1_feedback_mode: FeedbackMode,
    tier1_dismissible: bool,
    tier1_prompt: String,
    tier1_max_triggers: u32,

    /// Tier 2 configuration
    tier2_enabled: bool,
    tier2_sample_rate: f64,
    tier2_min_turns: u32,
    tier2_min_tool_calls: u32,
    tier2_min_compactions: u32,
    tier2_min_errors: u32,
    tier2_feedback_mode: FeedbackMode,
    tier2_dismissible: bool,
    tier2_prompt: String,
    tier2_max_triggers: u32,

    /// Tier 3 configuration
    tier3_enabled: bool,
    tier3_sample_rate: f64,
    tier3_min_turns: u32,
    tier3_requires_cancellation: bool,
    tier3_requires_revert: bool,
    tier3_requires_recovery: bool,
    tier3_feedback_mode: FeedbackMode,
    tier3_dismissible: bool,
    tier3_prompt: String,
    tier3_max_triggers: u32,

    /// A tier can trigger up to its configured max_triggers times (0 means unlimited).
    trigger_counts: std::collections::HashMap<FeedbackTier, u32>,

    requests_sent: u32,
    /// Time of the last feedback request (for cooldown tracking)
    last_request_time: Option<std::time::Instant>,
    /// Wall-clock timestamp of the last feedback request (for BQ ingestion)
    last_request_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl Default for FeedbackHeuristics {
    fn default() -> Self {
        Self::new()
    }
}

impl FeedbackHeuristics {
    pub fn new() -> Self {
        Self {
            enabled: true,

            // Global limits
            cooldown_seconds: 300, // 5 minutes
            max_requests_per_session: 3,

            // Tier 1: Standard engagement
            tier1_enabled: true,
            tier1_sample_rate: 0.0005, // 0.05%
            tier1_min_turns: 10,
            tier1_min_tool_calls: 5,
            tier1_min_compactions: 2,
            tier1_no_cancellations: true,
            tier1_feedback_mode: FeedbackMode::Thumbs,
            tier1_dismissible: true,
            tier1_prompt:
                "You've been using Grok Code productively! Would you mind sharing quick feedback?"
                    .to_string(),

            // Tier 2: Complex session with friction
            tier2_enabled: true,
            tier2_sample_rate: 0.0002, // 0.02%
            tier2_min_turns: 15,
            tier2_min_tool_calls: 10,
            tier2_min_compactions: 3,
            tier2_min_errors: 1,
            tier2_feedback_mode: FeedbackMode::ThumbsText,
            tier2_dismissible: true,
            tier2_prompt:
                "You've worked through a complex session. Your feedback would help us improve."
                    .to_string(),

            // Tier 3: Recovery or significant milestone
            tier3_enabled: true,
            tier3_sample_rate: 0.0001, // 0.01%
            tier3_min_turns: 20,
            tier3_requires_cancellation: false,
            tier3_requires_revert: false,
            tier3_requires_recovery: true, // requires cancellation OR revert
            tier3_feedback_mode: FeedbackMode::StarsText,
            tier3_dismissible: true,
            tier3_prompt:
                "Thanks for sticking with us through that session. Got a moment to share feedback?"
                    .to_string(),

            tier1_max_triggers: 1,
            tier2_max_triggers: 1,
            tier3_max_triggers: 1,
            trigger_counts: std::collections::HashMap::new(),
            requests_sent: 0,
            last_request_time: None,
            last_request_at: None,
        }
    }

    /// Preserves the triggered_tiers state and request tracking.
    pub fn update_config(&mut self, config: &FeedbackHeuristicsConfig) {
        use prod_mc_cli_chat_proxy_types::feedback_types::parse_feedback_mode_str;

        self.enabled = config.enabled;

        // Global limits
        self.cooldown_seconds = config.cooldown_seconds as u64;
        self.max_requests_per_session = config.max_requests_per_session as u32;

        // Tier 1
        self.tier1_enabled = config.tier1_enabled;
        self.tier1_sample_rate = config.tier1_sample_rate;
        self.tier1_min_turns = config.tier1_min_turns as u32;
        self.tier1_min_tool_calls = config.tier1_min_tool_calls as u32;
        self.tier1_min_compactions = config.tier1_min_compactions as u32;
        self.tier1_no_cancellations = config.tier1_no_cancellations;
        self.tier1_feedback_mode = parse_feedback_mode_str(&config.tier1_feedback_mode);
        self.tier1_dismissible = config.tier1_dismissible;
        self.tier1_prompt = config.tier1_prompt.clone();
        self.tier1_max_triggers = config.tier1_max_triggers as u32;

        // Tier 2
        self.tier2_enabled = config.tier2_enabled;
        self.tier2_sample_rate = config.tier2_sample_rate;
        self.tier2_min_turns = config.tier2_min_turns as u32;
        self.tier2_min_tool_calls = config.tier2_min_tool_calls as u32;
        self.tier2_min_compactions = config.tier2_min_compactions as u32;
        self.tier2_min_errors = config.tier2_min_errors as u32;
        self.tier2_feedback_mode = parse_feedback_mode_str(&config.tier2_feedback_mode);
        self.tier2_dismissible = config.tier2_dismissible;
        self.tier2_prompt = config.tier2_prompt.clone();
        self.tier2_max_triggers = config.tier2_max_triggers as u32;

        // Tier 3
        self.tier3_enabled = config.tier3_enabled;
        self.tier3_sample_rate = config.tier3_sample_rate;
        self.tier3_min_turns = config.tier3_min_turns as u32;
        self.tier3_requires_cancellation = config.tier3_requires_cancellation;
        self.tier3_requires_revert = config.tier3_requires_revert;
        self.tier3_requires_recovery = config.tier3_requires_recovery;
        self.tier3_feedback_mode = parse_feedback_mode_str(&config.tier3_feedback_mode);
        self.tier3_dismissible = config.tier3_dismissible;
        self.tier3_prompt = config.tier3_prompt.clone();
        self.tier3_max_triggers = config.tier3_max_triggers as u32;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn sample_rate(&self, tier: FeedbackTier) -> f64 {
        match tier {
            FeedbackTier::Tier1 => self.tier1_sample_rate,
            FeedbackTier::Tier2 => self.tier2_sample_rate,
            FeedbackTier::Tier3 => self.tier3_sample_rate,
        }
    }

    pub(crate) fn feedback_mode(&self, tier: FeedbackTier) -> FeedbackMode {
        match tier {
            FeedbackTier::Tier1 => self.tier1_feedback_mode,
            FeedbackTier::Tier2 => self.tier2_feedback_mode,
            FeedbackTier::Tier3 => self.tier3_feedback_mode,
        }
    }

    pub fn dismissible(&self, tier: FeedbackTier) -> bool {
        match tier {
            FeedbackTier::Tier1 => self.tier1_dismissible,
            FeedbackTier::Tier2 => self.tier2_dismissible,
            FeedbackTier::Tier3 => self.tier3_dismissible,
        }
    }

    pub fn prompt(&self, tier: FeedbackTier) -> &str {
        match tier {
            FeedbackTier::Tier1 => &self.tier1_prompt,
            FeedbackTier::Tier2 => &self.tier2_prompt,
            FeedbackTier::Tier3 => &self.tier3_prompt,
        }
    }

    /// Uses probabilistic sampling based on tier rates.
    pub fn evaluate(&mut self, signals: &SessionSignals) -> FeedbackEvaluation {
        if !self.enabled {
            return FeedbackEvaluation {
                trigger_condition: None,
                should_request: false,
                reason: "Feedback collection is disabled".to_string(),
            };
        }

        if self.requests_sent >= self.max_requests_per_session {
            return FeedbackEvaluation {
                trigger_condition: None,
                should_request: false,
                reason: format!(
                    "Max feedback requests reached ({}/{})",
                    self.requests_sent, self.max_requests_per_session
                ),
            };
        }

        if let Some(last_time) = self.last_request_time {
            let elapsed = last_time.elapsed();
            let cooldown = std::time::Duration::from_secs(self.cooldown_seconds);
            if elapsed < cooldown {
                let remaining = cooldown - elapsed;
                return FeedbackEvaluation {
                    trigger_condition: None,
                    should_request: false,
                    reason: format!(
                        "In cooldown period ({:.0}s remaining)",
                        remaining.as_secs_f64()
                    ),
                };
            }
        }

        // Check tiers in order of priority (Tier 3 is most specific, check first)
        if let Some(condition) = self.check_tier3(signals) {
            return self.maybe_request(condition);
        }

        if let Some(condition) = self.check_tier2(signals) {
            return self.maybe_request(condition);
        }

        if let Some(condition) = self.check_tier1(signals) {
            return self.maybe_request(condition);
        }

        FeedbackEvaluation {
            trigger_condition: None,
            should_request: false,
            reason: "No feedback tier criteria met".to_string(),
        }
    }

    /// Tier criteria without the sampling step.
    #[cfg(test)]
    fn check_tier(&self, tier: FeedbackTier, signals: &SessionSignals) -> bool {
        match tier {
            FeedbackTier::Tier1 => self.check_tier1(signals).is_some(),
            FeedbackTier::Tier2 => self.check_tier2(signals).is_some(),
            FeedbackTier::Tier3 => self.check_tier3(signals).is_some(),
        }
    }

    fn tier_exhausted(&self, tier: FeedbackTier) -> bool {
        let max = match tier {
            FeedbackTier::Tier1 => self.tier1_max_triggers,
            FeedbackTier::Tier2 => self.tier2_max_triggers,
            FeedbackTier::Tier3 => self.tier3_max_triggers,
        };
        max > 0 && self.trigger_counts.get(&tier).copied().unwrap_or(0) >= max
    }

    fn check_tier1(&self, signals: &SessionSignals) -> Option<TriggerCondition> {
        if !self.tier1_enabled {
            return None;
        }

        if self.tier_exhausted(FeedbackTier::Tier1) {
            return None;
        }

        // Tier 1: Sustained engagement without major issues
        let cancellation_check = if self.tier1_no_cancellations {
            signals.cancellation_count == 0
        } else {
            true
        };

        if signals.turn_count >= self.tier1_min_turns
            && signals.tool_call_count >= self.tier1_min_tool_calls
            && signals.compaction_count >= self.tier1_min_compactions
            && cancellation_check
        {
            return Some(TriggerCondition::tier1(signals));
        }

        None
    }

    fn check_tier2(&self, signals: &SessionSignals) -> Option<TriggerCondition> {
        if !self.tier2_enabled {
            return None;
        }

        if self.tier_exhausted(FeedbackTier::Tier2) {
            return None;
        }

        // Tier 2: Complex session with some friction but recovery
        if signals.turn_count >= self.tier2_min_turns
            && signals.tool_call_count >= self.tier2_min_tool_calls
            && signals.compaction_count >= self.tier2_min_compactions
            && signals.error_count >= self.tier2_min_errors
        {
            return Some(TriggerCondition::tier2(signals));
        }

        None
    }

    fn check_tier3(&self, signals: &SessionSignals) -> Option<TriggerCondition> {
        if !self.tier3_enabled {
            return None;
        }

        if self.tier_exhausted(FeedbackTier::Tier3) {
            return None;
        }

        // Tier 3: Recovery from significant issues
        let had_cancellation = signals.cancellation_count > 0;
        let had_revert = signals.has_reverted;

        let has_recovery_signal = if self.tier3_requires_recovery {
            had_cancellation || had_revert
        } else {
            // Check specific requirements
            let cancellation_ok = !self.tier3_requires_cancellation || had_cancellation;
            let revert_ok = !self.tier3_requires_revert || had_revert;
            cancellation_ok && revert_ok
        };

        if signals.turn_count >= self.tier3_min_turns && has_recovery_signal {
            return Some(TriggerCondition::tier3(
                signals,
                had_cancellation,
                had_revert,
            ));
        }

        None
    }

    fn maybe_request(&mut self, condition: TriggerCondition) -> FeedbackEvaluation {
        let tier = condition.tier;
        let should_sample = probabilistic_sample(self.sample_rate(tier));

        if should_sample {
            *self.trigger_counts.entry(tier).or_insert(0) += 1;
            // Track request for cooldown and max requests limits
            self.requests_sent += 1;
            self.last_request_time = Some(std::time::Instant::now());
            self.last_request_at = Some(chrono::Utc::now());
        }

        let reason = condition.trigger_reason();
        FeedbackEvaluation {
            trigger_condition: Some(condition),
            should_request: should_sample,
            reason: format!(
                "{}. {}",
                reason,
                if should_sample {
                    "Sampled for feedback."
                } else {
                    "Not sampled."
                }
            ),
        }
    }

    /// Number of feedback requests sent this session.
    pub fn requests_sent(&self) -> u32 {
        self.requests_sent
    }

    pub(crate) fn last_request_at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.last_request_at
    }
}

/// A feedback request to be sent to the client.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackRequest {
    pub request_id: String,
    pub session_id: String,
    pub tier: FeedbackTier,
    pub feedback_mode: FeedbackMode,
    pub stars: bool,
    pub thumbs: bool,
    pub text: bool,
    pub prompt: String,
    pub dismissible: bool,
    /// Trigger type identifier (e.g., "tier1_engagement", "tier2_complex_recovery")
    pub trigger_type: String,
    pub trigger_condition: TriggerCondition,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<serde_json::Value>,
}

impl FeedbackRequest {
    pub fn with_mode(
        session_id: String,
        trigger_condition: TriggerCondition,
        feedback_mode: FeedbackMode,
        dismissible: bool,
        prompt_override: Option<&str>,
    ) -> Self {
        let request_id = uuid::Uuid::now_v7().to_string();
        let tier = trigger_condition.tier;
        let prompt = match prompt_override {
            Some(p) if !p.is_empty() => p.to_string(),
            _ => match tier {
                FeedbackTier::Tier1 => {
                    "You've been using Grok Code productively! Would you mind sharing quick feedback?".to_string()
                }
                FeedbackTier::Tier2 => {
                    "You've worked through a complex session. Your feedback would help us improve.".to_string()
                }
                FeedbackTier::Tier3 => {
                    "Thanks for sticking with us through that session. Got a moment to share feedback?".to_string()
                }
            },
        };

        let (stars, thumbs, text) = match feedback_mode {
            FeedbackMode::Stars => (true, false, false),
            FeedbackMode::Thumbs => (false, true, false),
            FeedbackMode::Text => (false, false, true),
            FeedbackMode::StarsText => (true, false, true),
            FeedbackMode::ThumbsText => (false, true, true),
            _ => (false, true, false),
        };

        Self {
            request_id,
            session_id,
            tier,
            feedback_mode,
            prompt,
            dismissible,
            trigger_type: tier.trigger_type().to_string(),
            trigger_condition,
            context: None,
            stars,
            thumbs,
            text,
        }
    }
}

