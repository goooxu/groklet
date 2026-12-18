//! Bot-relay wire types: JSON-RPC method payloads, the closed hub error
//! enum, and the `bot.event` envelope.
//!
//! These types are the client-facing stability boundary. Gateway command
//! names and payloads pass through verbatim; this module does not type them.

use std::fmt;
use std::hash::{Hash, Hasher};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{JsonRpcError, Method};

/// Wire method strings a `hello_ack` `capabilities` list advertises for
/// the bot-relay surface.
pub const BOT_RELAY_CAPABILITIES: &[&str] = &[
    Method::BotCommand.as_wire_str(),
    Method::BotVncDescriptor.as_wire_str(),
    Method::BotRoster.as_wire_str(),
    Method::BotStatus.as_wire_str(),
    Method::BotTranscriptOffbox.as_wire_str(),
    Method::BotUsage.as_wire_str(),
    Method::BotSubscribe.as_wire_str(),
    Method::BotUnsubscribe.as_wire_str(),
    Method::BotBindConversation.as_wire_str(),
    Method::BotPresence.as_wire_str(),
    Method::BotEvent.as_wire_str(),
];

/// `bot.event` envelope version carried in [`BotEventEnvelope::v`].
pub const BOT_EVENT_ENVELOPE_V: u32 = 1;

/// Prefix of the `clientNonce` the hub mints for a prompt Grok chat sends to
/// a bot: `grok-chat.<conversationId>.<uuid>`. Clients may not send it.
pub const GROK_CHAT_CLIENT_NONCE_PREFIX: &str = "grok-chat.";

/// `reason` on `command_rejected` when the command is compiled in but not allowlisted.
pub const COMMAND_REJECTED_NOT_YET_ENABLED: &str = "not_yet_enabled";

/// `reason` on `command_rejected` when envelope `agentId` and `args.agentId` disagree.
pub const COMMAND_REJECTED_AGENT_ID_MISMATCH: &str = "agent_id_mismatch";

/// `reason` on `command_rejected` when `uploadAttachment` args JSON exceeds 3 MiB.
pub const COMMAND_REJECTED_ARGS_TOO_LARGE: &str = "args_too_large";

/// `reason` on `command_rejected` when required command args are missing or empty.
pub const COMMAND_REJECTED_ARGS_INVALID: &str = "args_invalid";

/// `reason` on `command_rejected` when the session's audience (owner vs. viewer) may not act on that agent.
pub const COMMAND_REJECTED_AUDIENCE_UNSUPPORTED: &str = "audience_unsupported";

/// `reason` on `command_rejected` when Live mode cannot accept attachments.
pub const COMMAND_REJECTED_ATTACHMENTS_NOT_SUPPORTED_IN_LIVE: &str =
    "attachments_not_supported_in_live";

/// `reason` on `command_rejected` when Live mode cannot interrupt or look up prompt acceptance.
pub const COMMAND_REJECTED_NOT_SUPPORTED_IN_LIVE: &str = "not_supported_in_live";

/// `reason` on `command_rejected` when attachUpload cannot fetch the file because this connection has no usable credential.
pub const COMMAND_REJECTED_ATTACHMENT_CREDENTIAL_UNAVAILABLE: &str =
    "attachment_credential_unavailable";

/// `reason` on `command_rejected` when the owning harness refused the send.
/// Nothing was accepted and the same message may be sent again. The upstream
/// `failureCode` is logged rather than surfaced, because this list is a closed
/// client contract.
pub const COMMAND_REJECTED_HARNESS_REFUSED: &str = "harness_refused";

/// `reason` on `command_rejected` when attachUpload cannot see the file (missing or not the caller's).
pub const COMMAND_REJECTED_ATTACHMENT_NOT_FOUND: &str = "attachment_not_found";

/// `reason` on `command_rejected` when the file exists but is not a BOT_CHAT upload.
pub const COMMAND_REJECTED_ATTACHMENT_WRONG_SOURCE: &str = "attachment_wrong_source";

/// `reason` on `command_rejected` when the stored BotChat object exceeds 25 MiB.
pub const COMMAND_REJECTED_ATTACHMENT_TOO_LARGE: &str = "attachment_too_large";

/// `reason` on `command_rejected` when the BotChat upload is not PostProcessDone.
pub const COMMAND_REJECTED_ATTACHMENT_NOT_READY: &str = "attachment_not_ready";

/// `reason` on `command_rejected` when the live box gateway refused a well-formed command with its own sentence.
/// The refusal is an HTTP 4xx carrying a JSON `error` body, or a 5xx whose `error`
/// names a missing or malformed agent id: `detail.upstream_message` carries that
/// sentence, and a `failureCode` lands in `detail.upstream` as
/// `code=<failureCode>`. Nothing was accepted.
pub const COMMAND_REJECTED_BOX_REFUSED: &str = "box_refused";

/// `reason` on `command_rejected` when the box refused a well-formed catalog method (capability skew, not a client catalog bug).
pub const COMMAND_REJECTED_GATEWAY_UNKNOWN_METHOD: &str = "gateway/unknown-method";

/// `reason` on `command_rejected` when the target agent's harness owns this state and exposes no RPC for the operation.
/// The box never held the state, so a box answer would be empty or a ghost.
pub const COMMAND_REJECTED_TEMPORAL_UNSUPPORTED: &str = "temporal_unsupported";

/// `reason` on `command_rejected` when the upstream answered the voice mint with `invalid_argument` or a voice harness call with `not_found`: voice calling is not enabled for this account, or the mint was refused.
/// `detail.upstream` keeps the `status=... connect=...` excerpt and
/// `detail.upstream_message` the sentence.
pub const COMMAND_REJECTED_VOICE_CALL_UNAVAILABLE: &str = "voice_call_unavailable";

/// `reason` on `command_rejected` when the upstream refused `setMainAgent` because the main bot feature is not enabled for this account: `getMainAgent` still reads the pointer, but nothing can write it until the account is enrolled.
/// `detail.upstream` keeps the `status=400 connect=invalid_argument` excerpt
/// and `detail.upstream_message` the sentence.
pub const COMMAND_REJECTED_MAIN_AGENT_NOT_ENABLED: &str = "main_agent_not_enabled";

/// Every `command_rejected` reason above, sorted. Codegen fails if this
/// disagrees with the `COMMAND_REJECTED_*` consts, and the hub checks its
/// metrics label set against it, so a new reason cannot land uncounted.
pub const COMMAND_REJECTED_REASONS: &[&str] = &[
    COMMAND_REJECTED_AGENT_ID_MISMATCH,
    COMMAND_REJECTED_ARGS_INVALID,
    COMMAND_REJECTED_ARGS_TOO_LARGE,
    COMMAND_REJECTED_ATTACHMENTS_NOT_SUPPORTED_IN_LIVE,
    COMMAND_REJECTED_ATTACHMENT_CREDENTIAL_UNAVAILABLE,
    COMMAND_REJECTED_ATTACHMENT_NOT_FOUND,
    COMMAND_REJECTED_ATTACHMENT_NOT_READY,
    COMMAND_REJECTED_ATTACHMENT_TOO_LARGE,
    COMMAND_REJECTED_ATTACHMENT_WRONG_SOURCE,
    COMMAND_REJECTED_AUDIENCE_UNSUPPORTED,
    COMMAND_REJECTED_BOX_REFUSED,
    COMMAND_REJECTED_GATEWAY_UNKNOWN_METHOD,
    COMMAND_REJECTED_HARNESS_REFUSED,
    COMMAND_REJECTED_MAIN_AGENT_NOT_ENABLED,
    COMMAND_REJECTED_NOT_SUPPORTED_IN_LIVE,
    COMMAND_REJECTED_NOT_YET_ENABLED,
    COMMAND_REJECTED_TEMPORAL_UNSUPPORTED,
    COMMAND_REJECTED_VOICE_CALL_UNAVAILABLE,
];

/// True only when the hub classified a box unknown-method refusal.
/// False for `unknown_method` (catalog-miss), `not_yet_enabled`,
/// `host_only`, and every non-`command_rejected` code.
pub fn is_gateway_method_unsupported(err: &BotRelayError) -> bool {
    err.code == BotRelayErrorCode::CommandRejected
        && err.reason.as_deref() == Some(COMMAND_REJECTED_GATEWAY_UNKNOWN_METHOD)
}

// ── Shared empty payloads ────────────────────────────────────────────────

/// Empty JSON object (`{}`). Used by verbs whose design params/result are `{}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotEmptyParams {}

/// Empty JSON object (`{}`). Alias of [`BotEmptyParams`].
pub type BotEmptyResult = BotEmptyParams;

// ── bot.command ──────────────────────────────────────────────────────────

/// `bot.command` params. `name` and `args` are upstream-verbatim.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotCommandParams {
    pub agent_id: String,
    pub name: String,
    pub args: serde_json::Value,
}

/// Upstream-verbatim command result. Not interpreted by this crate.
pub type BotCommandResult = serde_json::Value;

// ── bot.vncDescriptor ────────────────────────────────────────────────────

/// `bot.vncDescriptor` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotVncDescriptorParams {
    pub agent_id: String,
}

/// `bot.vncDescriptor` result.
///
/// `expires_hint` is unix milliseconds. `null` means a legacy network-token
/// URL (valid until pod migration); a concrete value is the port-token
/// expiry the client should refresh before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotVncDescriptorResult {
    pub vnc_url: String,
    /// Unix time in milliseconds, or `null` when the URL has no expiry.
    /// Present as `null` on the wire when unset; omitted keys also read as `None`.
    #[serde(default)]
    pub expires_hint: Option<i64>,
}

// ── bot.roster ───────────────────────────────────────────────────────────

/// `bot.roster` params. A live read from the box that may wake a
/// hibernated box. The hub bounds the wait and, while the box is coming up,
/// answers either a retryable `box_unavailable` (`box_waking` /
/// `box_hibernated` / `wake_failed`) or `box_migrating`, or, when it
/// remembers one, the last live roster with `rememberedAtMs` set and every
/// row `unknown`; an empty `agents` list is only ever a real answer from a
/// live box, never the result of a failure.
pub type BotRosterParams = BotEmptyParams;

fn default_viewer_is_owner() -> bool {
    true
}

/// One roster row, read live from the box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRosterEntry {
    pub agent_id: String,
    pub name: String,
    /// One of `running`, `idle` or `unknown`.
    pub status: String,
    /// `false` marks a row shared with the viewer; mutations on it are
    /// rejected with `audience_unsupported`.
    #[serde(default = "default_viewer_is_owner")]
    pub viewer_is_owner: bool,
    /// Unix time in milliseconds of the agent's last turn, when the box
    /// reports one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_turn_at: Option<i64>,
    /// Box `avatarColor`. A short palette id, never an image payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_color: Option<String>,
    /// Box `avatarShape`. A short glyph name, never an image payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_shape: Option<String>,
    /// Sidebar hide. Omitted means unknown, not false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_from_sidebar: Option<bool>,
    /// Custom-picture presence. Omitted means unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_custom_image: Option<bool>,
}

impl Default for BotRosterEntry {
    /// Mirrors the serde default so `..Default::default()` reads as an owned row.
    fn default() -> Self {
        BotRosterEntry {
            agent_id: String::new(),
            name: String::new(),
            status: String::new(),
            viewer_is_owner: true,
            last_turn_at: None,
            avatar_color: None,
            avatar_shape: None,
            hidden_from_sidebar: None,
            has_custom_image: None,
        }
    }
}

/// `bot.roster` result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRosterResult {
    pub agents: Vec<BotRosterEntry>,
    /// Unix time in milliseconds of the live read this roster was remembered
    /// from. Present only when the box was not ready and the hub served the
    /// last live roster in its place; every row then reads `unknown`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remembered_at_ms: Option<i64>,
}

// ── bot.status ───────────────────────────────────────────────────────────

/// `bot.status` params. Cold — never wakes the box.
pub type BotStatusParams = BotEmptyParams;

/// Off-box run state. Senders emit only the named variants. Receivers
/// treat any unknown wire string as [`Self::Unknown`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BotRunState {
    Absent,
    Hibernated,
    Running,
    Unknown,
}

impl BotRunState {
    pub const ALL: &'static [Self] =
        &[Self::Absent, Self::Hibernated, Self::Running, Self::Unknown];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Hibernated => "hibernated",
            Self::Running => "running",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_wire(s: &str) -> Self {
        match s {
            "absent" => Self::Absent,
            "hibernated" => Self::Hibernated,
            "running" => Self::Running,
            _ => Self::Unknown,
        }
    }
}

impl fmt::Display for BotRunState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BotRunState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Self::from_wire(&s))
    }
}

/// `bot.status` result: off-box run state.
///
/// `runState` is a string on the wire. Generated clients see `string` and
/// compare against [`BotRunState`]. Unknown values degrade to `unknown`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotStatusResult {
    pub run_state: BotRunState,
}

// ── bot.transcript.offbox ────────────────────────────────────────────────

/// `bot.transcript.offbox` params. Cold — never wakes the box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTranscriptOffboxParams {
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// `bot.transcript.offbox` result. `entries` is the upstream page, verbatim.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTranscriptOffboxResult {
    pub entries: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

// ── transcript entries ───────────────────────────────────────────────────

/// Fields the hub merges into every transcript entry it decodes from the
/// durable store — `getAgentTranscriptTail` / window / thread reads and
/// `transcript` events alike — next to the box's own fields. Entries the box
/// answers directly carry none of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTranscriptEntryStamp {
    /// Grows with every write to the entry, so of two copies with the same id
    /// the higher `entry_version` is the newer one. Taken from the store's
    /// per-agent write sequence, so versions are not contiguous per entry and
    /// only compare between copies of the same entry.
    pub entry_version: u64,
}

// ── bot.usage ────────────────────────────────────────────────────────────

/// `bot.usage` params. Cold — never wakes the box.
pub type BotUsageParams = BotEmptyParams;

/// `bot.usage` result: the caller's weekly Grok Bot allowance. Percent-only
/// by contract — no currency amounts cross the wire — so clients render a
/// meter, not a balance.
///
/// `usage_percent` is absent when the account has no personal meter (a
/// pooled team allowance, or a zero denominator with no grants). It is not
/// clamped: on-demand overage reads above 100.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotUsageResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_percent: Option<f64>,
    /// Unix time in milliseconds of the current period start.
    pub current_period_start_ms: i64,
    /// Unix time in milliseconds of the next reset, or of the trial expiry
    /// when `trial` is set. Absent until the user's first metered turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_reset_at_ms: Option<i64>,
    pub has_available_usage: bool,
    pub has_non_zero_included_limit: bool,
    pub included_limit_zero: bool,
    /// The allowance is a live trial grant rather than a weekly bucket.
    pub trial: bool,
    pub is_team_seat: bool,
    /// `supergrok-plus` / `supergrok-heavy` when the SuperGrok tier is the
    /// population funding the meter; absent when another plan funds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub funding_plan: Option<String>,
    /// Server-owned meter label (e.g. `SuperGrok Heavy`, `Grok Bot Plan`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_label: Option<String>,
    /// Where the caller manages on-demand usage for this meter.
    pub manage_url: String,
    pub on_demand_eligible: bool,
    pub on_demand_enabled: bool,
}

// ── bot.subscribe / bot.unsubscribe ──────────────────────────────────────

/// `bot.subscribe` / `bot.unsubscribe` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotSubscribeParams {
    pub agent_ids: Vec<String>,
    /// Opt in to full-fidelity SSE payloads (inline avatars). Default slim.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full_fidelity: bool,
}

/// `bot.unsubscribe` params — same shape as [`BotSubscribeParams`].
pub type BotUnsubscribeParams = BotSubscribeParams;

/// `bot.subscribe` result.
pub type BotSubscribeResult = BotEmptyResult;

/// `bot.unsubscribe` result.
pub type BotUnsubscribeResult = BotEmptyResult;

// ── bot.bindConversation ─────────────────────────────────────────────────

/// `bot.bindConversation` params. Binding is an index only; the hub never
/// infers a command target from `conversationId`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotBindConversationParams {
    pub conversation_id: String,
    pub agent_ids: Vec<String>,
    pub primary: String,
}

/// `bot.bindConversation` result.
pub type BotBindConversationResult = BotEmptyResult;

// ── bot.presence ─────────────────────────────────────────────────────────

/// `bot.presence` params. A connection views at most one agent; `viewing:
/// true` for a new agent replaces the previous one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotPresenceParams {
    pub agent_id: String,
    pub viewing: bool,
}

/// `bot.presence` result.
pub type BotPresenceResult = BotEmptyResult;

// ── Closed error enum ────────────────────────────────────────────────────

/// Closed hub-owned error code. This list is the client stability boundary.
///
/// Senders emit only these codes. Receivers treat any unknown wire string
/// as `upstream_error` and keep `retryable` / `detail`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BotRelayErrorCode {
    IdentityUnavailable,
    /// The xAI account has never been linked to a Cursor account. The user
    /// must run the link flow (or JIT provisions once opted in).
    LinkRequired,
    /// The link was explicitly removed (a sticky unlink on the Cursor
    /// side). Re-linking takes an explicit flow, never a silent retry.
    LinkRemoved,
    /// Linking needs the user's recorded consent before an existing Cursor
    /// account can be attached. Definitive until the consent UX runs.
    ConsentRequired,
    /// Enterprise-managed on either side (enterprise-claimed email domain,
    /// active team, or server-side enterprise policy); the flow serves
    /// self-serve accounts only. `reason` names which rule refused.
    EnterpriseUnsupported,
    /// The matched Cursor account is on legacy request-based pricing.
    LegacyPricingUnsupported,
    /// The xAI account has no verified email, so no Cursor account can be
    /// matched or created. Fixable on the xAI side.
    EmailUnverified,
    /// Linking hit a conflict that needs manual resolution: the email
    /// matches multiple accounts, or a 1:1 link rule declined the pair.
    /// `reason` distinguishes.
    LinkConflict,
    /// A link exists, but its Cursor account is gone or unusable.
    CursorAccountUnavailable,
    /// Definitive self-serve refusal this client build does not know more
    /// precisely (a reason token newer than the mapping). `reason` carries
    /// the token verbatim.
    LinkUnsupported,
    /// The linked Cursor account, or a Cursor team that seats it, is in
    /// Privacy Mode (Legacy), which refuses cloud-agent storage. Definitive
    /// until the user (or a team admin) switches to Privacy Mode. `reason`
    /// is `personal` or `team`.
    LegacyPrivacyUnsupported,
    NoPlan,
    UsageExhausted,
    BoxMigrating,
    BoxRecreating,
    BoxUnavailable,
    CommandRejected,
    ComputerUnavailable,
    UpstreamError,
}

impl BotRelayErrorCode {
    pub const ALL: &'static [Self] = &[
        Self::IdentityUnavailable,
        Self::LinkRequired,
        Self::LinkRemoved,
        Self::ConsentRequired,
        Self::EnterpriseUnsupported,
        Self::LegacyPricingUnsupported,
        Self::EmailUnverified,
        Self::LinkConflict,
        Self::CursorAccountUnavailable,
        Self::LinkUnsupported,
        Self::LegacyPrivacyUnsupported,
        Self::NoPlan,
        Self::UsageExhausted,
        Self::BoxMigrating,
        Self::BoxRecreating,
        Self::BoxUnavailable,
        Self::CommandRejected,
        Self::ComputerUnavailable,
        Self::UpstreamError,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IdentityUnavailable => "identity_unavailable",
            Self::LinkRequired => "link_required",
            Self::LinkRemoved => "link_removed",
            Self::ConsentRequired => "consent_required",
            Self::EnterpriseUnsupported => "enterprise_unsupported",
            Self::LegacyPricingUnsupported => "legacy_pricing_unsupported",
            Self::EmailUnverified => "email_unverified",
            Self::LinkConflict => "link_conflict",
            Self::CursorAccountUnavailable => "cursor_account_unavailable",
            Self::LinkUnsupported => "link_unsupported",
            Self::LegacyPrivacyUnsupported => "legacy_privacy_unsupported",
            Self::NoPlan => "no_plan",
            Self::UsageExhausted => "usage_exhausted",
            Self::BoxMigrating => "box_migrating",
            Self::BoxRecreating => "box_recreating",
            Self::BoxUnavailable => "box_unavailable",
            Self::CommandRejected => "command_rejected",
            Self::ComputerUnavailable => "computer_unavailable",
            Self::UpstreamError => "upstream_error",
        }
    }

    /// Parse a wire code. Unknown strings become [`Self::UpstreamError`].
    pub fn from_wire(s: &str) -> Self {
        match s {
            "identity_unavailable" => Self::IdentityUnavailable,
            "link_required" => Self::LinkRequired,
            "link_removed" => Self::LinkRemoved,
            "consent_required" => Self::ConsentRequired,
            "enterprise_unsupported" => Self::EnterpriseUnsupported,
            "legacy_pricing_unsupported" => Self::LegacyPricingUnsupported,
            "email_unverified" => Self::EmailUnverified,
            "link_conflict" => Self::LinkConflict,
            "cursor_account_unavailable" => Self::CursorAccountUnavailable,
            "link_unsupported" => Self::LinkUnsupported,
            "legacy_privacy_unsupported" => Self::LegacyPrivacyUnsupported,
            "no_plan" => Self::NoPlan,
            "usage_exhausted" => Self::UsageExhausted,
            "box_migrating" => Self::BoxMigrating,
            "box_recreating" => Self::BoxRecreating,
            "box_unavailable" => Self::BoxUnavailable,
            "command_rejected" => Self::CommandRejected,
            "computer_unavailable" => Self::ComputerUnavailable,
            _ => Self::UpstreamError,
        }
    }

    /// The `(numeric, key)` JSON-RPC class from [`crate::ERROR_CODES`] for
    /// every code — the single exhaustive mapping both
    /// [`Self::jsonrpc_numeric`] and [`Self::jsonrpc_code_key`] project
    /// from, so the two companion values cannot drift and adding a variant
    /// forces an intentional classification.
    const fn jsonrpc_class(self) -> (i32, &'static str) {
        match self {
            Self::NoPlan
            | Self::LinkRequired
            | Self::LinkRemoved
            | Self::ConsentRequired
            | Self::EnterpriseUnsupported
            | Self::LegacyPricingUnsupported
            | Self::EmailUnverified
            | Self::LinkConflict
            | Self::CursorAccountUnavailable
            | Self::LinkUnsupported
            | Self::LegacyPrivacyUnsupported => (-32003, "forbidden"),
            Self::UsageExhausted => (-32099, "rate_limited"),
            Self::IdentityUnavailable
            | Self::BoxMigrating
            | Self::BoxRecreating
            | Self::BoxUnavailable
            | Self::ComputerUnavailable => (-32013, "tool_unavailable"),
            Self::CommandRejected => (-32600, "invalid_request"),
            Self::UpstreamError => (-32603, "internal_error"),
        }
    }

    /// Closest existing [`crate::ERROR_CODES`] numeric. Receivers switch on
    /// the string [`Self::as_str`] in `data`, not this companion.
    pub const fn jsonrpc_numeric(self) -> i32 {
        self.jsonrpc_class().0
    }

    /// Whether this is a definitive link-state refusal of the account
    /// link: never retryable, always carries the machine `reason` token.
    pub const fn is_link_state(self) -> bool {
        matches!(
            self,
            Self::LinkRequired
                | Self::LinkRemoved
                | Self::ConsentRequired
                | Self::EnterpriseUnsupported
                | Self::LegacyPricingUnsupported
                | Self::EmailUnverified
                | Self::LinkConflict
                | Self::CursorAccountUnavailable
                | Self::LinkUnsupported
        )
    }

    /// [`crate::ERROR_CODES`] key paired with [`Self::jsonrpc_numeric`].
    pub const fn jsonrpc_code_key(self) -> &'static str {
        self.jsonrpc_class().1
    }
}

/// The link-state subset of [`BotRelayErrorCode`] as its own type, so
/// constructors that only accept link states are infallible by shape
/// instead of guarded by asserts. Converts losslessly into the wire enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkStateCode {
    LinkRequired,
    LinkRemoved,
    ConsentRequired,
    EnterpriseUnsupported,
    LegacyPricingUnsupported,
    EmailUnverified,
    LinkConflict,
    CursorAccountUnavailable,
    LinkUnsupported,
}

impl From<LinkStateCode> for BotRelayErrorCode {
    fn from(code: LinkStateCode) -> Self {
        match code {
            LinkStateCode::LinkRequired => Self::LinkRequired,
            LinkStateCode::LinkRemoved => Self::LinkRemoved,
            LinkStateCode::ConsentRequired => Self::ConsentRequired,
            LinkStateCode::EnterpriseUnsupported => Self::EnterpriseUnsupported,
            LinkStateCode::LegacyPricingUnsupported => Self::LegacyPricingUnsupported,
            LinkStateCode::EmailUnverified => Self::EmailUnverified,
            LinkStateCode::LinkConflict => Self::LinkConflict,
            LinkStateCode::CursorAccountUnavailable => Self::CursorAccountUnavailable,
            LinkStateCode::LinkUnsupported => Self::LinkUnsupported,
        }
    }
}

/// The reverse of the `From` above: `Err` carries the non-link-state code back.
impl TryFrom<BotRelayErrorCode> for LinkStateCode {
    type Error = BotRelayErrorCode;

    fn try_from(code: BotRelayErrorCode) -> Result<Self, Self::Error> {
        match code {
            BotRelayErrorCode::LinkRequired => Ok(Self::LinkRequired),
            BotRelayErrorCode::LinkRemoved => Ok(Self::LinkRemoved),
            BotRelayErrorCode::ConsentRequired => Ok(Self::ConsentRequired),
            BotRelayErrorCode::EnterpriseUnsupported => Ok(Self::EnterpriseUnsupported),
            BotRelayErrorCode::LegacyPricingUnsupported => Ok(Self::LegacyPricingUnsupported),
            BotRelayErrorCode::EmailUnverified => Ok(Self::EmailUnverified),
            BotRelayErrorCode::LinkConflict => Ok(Self::LinkConflict),
            BotRelayErrorCode::CursorAccountUnavailable => Ok(Self::CursorAccountUnavailable),
            BotRelayErrorCode::LinkUnsupported => Ok(Self::LinkUnsupported),
            BotRelayErrorCode::IdentityUnavailable
            | BotRelayErrorCode::LegacyPrivacyUnsupported
            | BotRelayErrorCode::NoPlan
            | BotRelayErrorCode::UsageExhausted
            | BotRelayErrorCode::BoxMigrating
            | BotRelayErrorCode::BoxRecreating
            | BotRelayErrorCode::BoxUnavailable
            | BotRelayErrorCode::CommandRejected
            | BotRelayErrorCode::ComputerUnavailable
            | BotRelayErrorCode::UpstreamError => Err(code),
        }
    }
}

impl fmt::Display for BotRelayErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BotRelayErrorCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Self::from_wire(&s))
    }
}

/// How one of the caller's Grok accounts signs in. Senders emit only the
/// named variants. Receivers treat any unknown wire string as
/// [`Self::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BotRelaySignIn {
    X,
    Google,
    Apple,
    Password,
    Github,
    Sso,
    EmailCode,
    Other,
}

impl BotRelaySignIn {
    pub const ALL: &'static [Self] = &[
        Self::X,
        Self::Google,
        Self::Apple,
        Self::Password,
        Self::Github,
        Self::Sso,
        Self::EmailCode,
        Self::Other,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Google => "google",
            Self::Apple => "apple",
            Self::Password => "password",
            Self::Github => "github",
            Self::Sso => "sso",
            Self::EmailCode => "email_code",
            Self::Other => "other",
        }
    }

    pub fn from_wire(s: &str) -> Self {
        match s {
            "x" => Self::X,
            "google" => Self::Google,
            "apple" => Self::Apple,
            "password" => Self::Password,
            "github" => Self::Github,
            "sso" => Self::Sso,
            "email_code" => Self::EmailCode,
            _ => Self::Other,
        }
    }
}

impl fmt::Display for BotRelaySignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BotRelaySignIn {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Self::from_wire(&s))
    }
}

/// One of the caller's other Grok accounts on the same verified email.
///
/// `signIn` is a string on the wire. Generated clients see `string` and
/// compare against [`BotRelaySignIn`]. Unknown values degrade to `other`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRelaySiblingAccount {
    pub sign_in: BotRelaySignIn,
    /// X username without `@`, Google / password / email-code email, GitHub username.
    /// Absent for Apple / SSO / other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// Unix time in milliseconds the account was created.
    pub created_at_ms: i64,
    /// This sibling holds a live relay session in the hub, so it is the
    /// account Cursor is linked to. At most one account in a list is `true`.
    pub linked: bool,
}

/// Cap on [`BotRelayErrorDetail::upstream_message`], in chars.
pub const UPSTREAM_MESSAGE_MAX_CHARS: usize = 240;

/// Structured context on a bot-relay error. `upstream` is an opaque
/// diagnostic present for debugging only; clients must not parse it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRelayErrorDetail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    /// The upstream's own user-facing sentence for a refusal, trimmed and
    /// capped at [`UPSTREAM_MESSAGE_MAX_CHARS`] chars. Never the raw body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_message: Option<String>,
    /// Set only on `link_conflict` with reason `jit_link_declined` when the
    /// sibling lookup succeeded and found at least one account. Ordered by
    /// `createdAtMs`. Absent when the lookup failed or found nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sibling_accounts: Option<Vec<BotRelaySiblingAccount>>,
}

/// Hub-owned bot-relay error object.
///
/// Wire form: `{code, retryable, detail, reason?}`.
/// `detail` is always present (empty object when unused).
/// `reason` is set for [`BotRelayErrorCode::CommandRejected`] and for the
/// link-state codes ([`BotRelayErrorCode::is_link_state`]), where it
/// carries the exchange's machine reason token for per-case client copy.
///
/// On the JSON-RPC envelope this object is `error.data`. Receivers
/// switch on `data.code`. The envelope `error.message` is the snake_case
/// [`BotRelayErrorCode`].
///
/// `code` is a string on the wire. Generated clients see `string` and
/// compare against [`BotRelayErrorCode`]. Unknown values degrade to
/// `upstream_error` while preserving `retryable` and `detail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRelayError {
    pub code: BotRelayErrorCode,
    pub retryable: bool,
    #[serde(default)]
    pub detail: BotRelayErrorDetail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl From<&BotRelayError> for JsonRpcError {
    fn from(err: &BotRelayError) -> Self {
        let data = serde_json::to_value(err);
        debug_assert!(data.is_ok(), "BotRelayError must serialize");
        JsonRpcError {
            code: err.code.jsonrpc_numeric(),
            message: err.code.as_str().to_owned(),
            data: data.ok(),
        }
    }
}

impl From<BotRelayError> for JsonRpcError {
    fn from(err: BotRelayError) -> Self {
        JsonRpcError::from(&err)
    }
}

// ── Event channel ────────────────────────────────────────────────────────

/// Enumerated hub-owned event channel. Prefixed `hub:` so the set is
/// structurally disjoint from any unprefixed upstream channel name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum HubChannel {
    #[serde(rename = "hub:turn_started")]
    TurnStarted,
    #[serde(rename = "hub:turn_finished")]
    TurnFinished,
    #[serde(rename = "hub:resync_required")]
    ResyncRequired,
}

impl HubChannel {
    pub const ALL: &'static [Self] = &[Self::TurnStarted, Self::TurnFinished, Self::ResyncRequired];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TurnStarted => "hub:turn_started",
            Self::TurnFinished => "hub:turn_finished",
            Self::ResyncRequired => "hub:resync_required",
        }
    }

    pub fn from_wire(s: &str) -> Option<Self> {
        match s {
            "hub:turn_started" => Some(Self::TurnStarted),
            "hub:turn_finished" => Some(Self::TurnFinished),
            "hub:resync_required" => Some(Self::ResyncRequired),
            _ => None,
        }
    }
}

impl fmt::Display for HubChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Future `hub:*` channel this crate does not yet name. Constructed only
/// via [`BotEventChannel::from_wire`]; the string includes the `hub:` prefix.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HubUnknownChannel(String);

impl HubUnknownChannel {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Upstream-verbatim channel. Never starts with `hub:`. Constructed only
/// via [`BotEventChannel::from_wire`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UpstreamChannel(String);

impl UpstreamChannel {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `bot.event` channel: an upstream-verbatim string or a hub-owned `hub:*`
/// name.
///
/// Known `hub:*` values are [`Self::Hub`]. Any other `hub:`-prefixed
/// string is [`Self::HubUnknown`]. Non-`hub:` strings are [`Self::Upstream`].
#[derive(Debug, Clone)]
pub enum BotEventChannel {
    Hub(HubChannel),
    HubUnknown(HubUnknownChannel),
    Upstream(UpstreamChannel),
}

impl BotEventChannel {
    pub fn from_wire(s: impl Into<String>) -> Self {
        let s = s.into();
        if let Some(hub) = HubChannel::from_wire(&s) {
            return Self::Hub(hub);
        }
        if s.starts_with("hub:") {
            return Self::HubUnknown(HubUnknownChannel(s));
        }
        Self::Upstream(UpstreamChannel(s))
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Hub(hub) => hub.as_str(),
            Self::HubUnknown(s) => s.as_str(),
            Self::Upstream(s) => s.as_str(),
        }
    }
}

impl From<HubChannel> for BotEventChannel {
    fn from(hub: HubChannel) -> Self {
        Self::Hub(hub)
    }
}

impl PartialEq for BotEventChannel {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for BotEventChannel {}

impl Hash for BotEventChannel {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl fmt::Display for BotEventChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for BotEventChannel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BotEventChannel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Self::from_wire(s))
    }
}

// ── Hub-owned event bodies ───────────────────────────────────────────────

/// Body of `hub:turn_started` (`event` when [`HubChannel::TurnStarted`]).
///
/// The hub mints `turn_id` when it sees the agent's `isRunning` level rise
/// and repeats it on the matching [`HubTurnFinishedEvent`], so a client can
/// tell which running span a finish closes. A subscriber joining mid-turn
/// receives the running turn's start first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubTurnStartedEvent {
    pub agent_id: String,
    pub turn_id: String,
}

/// Body of `hub:turn_finished` (`event` when [`HubChannel::TurnFinished`]).
///
/// `turn_id` matches the [`HubTurnStartedEvent`] that opened the span;
/// empty from hubs that predate turn ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubTurnFinishedEvent {
    pub agent_id: String,
    pub conversation_ids: Vec<String>,
    pub preview: String,
    #[serde(default)]
    pub turn_id: String,
}

/// Body of `hub:resync_required` (`event` when [`HubChannel::ResyncRequired`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubResyncRequiredEvent {
    pub agent_id: String,
}

// ── bot.event envelope ───────────────────────────────────────────────────

/// `bot.event` envelope v1 (`v == `[`BOT_EVENT_ENVELOPE_V`]).
///
/// `seq` is a per-(connection, agent) monotonic counter starting at 1 on
/// each `bot.subscribe`. It is an ordering reference, not a dedupe key
/// (a redelivered event gets a fresh `seq`) and is never comparable
/// across connections. Resync is signaled by [`HubChannel::ResyncRequired`]
/// or a reconnect, never inferred from `seq`.
///
/// [`Self::event_id`] is reserved for content-identity dedupe and is
/// omitted from the wire when `None`.
///
/// `event` is upstream-verbatim for [`BotEventChannel::Upstream`]. For
/// [`HubChannel::TurnStarted`] it is [`HubTurnStartedEvent`]; for
/// [`HubChannel::TurnFinished`] it is [`HubTurnFinishedEvent`]; for
/// [`HubChannel::ResyncRequired`] it is [`HubResyncRequiredEvent`].
///
/// `channel` is a string on the wire. Typeshare cannot express the
/// hub / hub-unknown / upstream split, so generated clients see `string`.
/// Compare against [`HubChannel`] for the known `hub:*` values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotEventEnvelope {
    pub v: u32,
    pub agent_id: String,
    // typeshare panics on bare 64-bit ints; `I54` is a JS-safe number.
    pub seq: u64,
    pub channel: BotEventChannel,
    pub event: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
}

impl BotEventEnvelope {
    pub fn new(
        agent_id: impl Into<String>,
        seq: u64,
        channel: impl Into<BotEventChannel>,
        event: serde_json::Value,
    ) -> Self {
        Self {
            v: BOT_EVENT_ENVELOPE_V,
            agent_id: agent_id.into(),
            seq,
            channel: channel.into(),
            event,
            event_id: None,
        }
    }
}

