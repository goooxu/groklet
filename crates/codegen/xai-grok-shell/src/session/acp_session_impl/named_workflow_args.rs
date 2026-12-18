use xai_grok_sampling_types::{ReasoningEffort, ReasoningEffortOption};

pub(crate) struct NamedWorkflowArgs {
    pub args: serde_json::Value,
    pub objective: String,
    pub agent_budget: Option<u64>,
    pub effort: Option<ReasoningEffort>,
}

#[derive(serde::Deserialize)]
struct KnownLaunchArgs {
    #[serde(default)]
    objective: ObjectiveArg,
    #[serde(default)]
    query: ObjectiveArg,
    #[serde(default, deserialize_with = "deserialize_agent_budget")]
    agent_budget: Option<AgentBudget>,
    #[serde(default)]
    effort: Option<serde_json::Value>,
}

#[derive(Default, serde::Deserialize)]
#[serde(untagged)]
enum ObjectiveArg {
    Text(String),
    Other(serde_json::Value),
    #[default]
    Missing,
}

impl ObjectiveArg {
    fn resolve(self, query: Self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text),
            Self::Other(value) => {
                drop(value);
                None
            }
            Self::Missing => match query {
                Self::Text(text) => Some(text),
                Self::Other(value) => {
                    drop(value);
                    None
                }
                Self::Missing => None,
            },
        }
    }
}

struct AgentBudget(u64);

impl AgentBudget {
    fn try_new(value: u64) -> Result<Self, String> {
        if value == 0 {
            return Err("`agent_budget` must be a positive integer".to_string());
        }
        if value > crate::session::workflow::MAX_AGENT_BUDGET {
            return Err(format!(
                "`agent_budget` must be at most {} agents",
                crate::session::workflow::MAX_AGENT_BUDGET
            ));
        }
        Ok(Self(value))
    }

    fn into_inner(self) -> u64 {
        self.0
    }
}

fn deserialize_agent_budget<'de, D>(deserializer: D) -> Result<Option<AgentBudget>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
    let budget = value
        .as_u64()
        .ok_or_else(|| serde::de::Error::custom("`agent_budget` must be a positive integer"))?;
    AgentBudget::try_new(budget)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

struct WorkflowEffort(ReasoningEffort);

impl WorkflowEffort {
    fn try_new(value: &str, effort_options: &[ReasoningEffortOption]) -> Result<Self, String> {
        if let Ok(effort) = value.parse::<ReasoningEffort>() {
            return Ok(Self(effort));
        }
        effort_options
            .iter()
            .find(|option| {
                option.id.eq_ignore_ascii_case(value) || option.label.eq_ignore_ascii_case(value)
            })
            .map(|option| Self(option.value))
            .ok_or_else(|| format!("invalid workflow `effort`: unknown reasoning effort '{value}'"))
    }

    fn into_inner(self) -> ReasoningEffort {
        self.0
    }
}

pub(crate) fn parse_named_workflow_args(
    input: &str,
    description: &str,
    effort_options: &[ReasoningEffortOption],
) -> Result<NamedWorkflowArgs, String> {
    let input = input.trim();
    let (flag_budget, flag_effort, input) = parse_named_workflow_flags(input, effort_options)?;
    if input.is_empty() {
        return Ok(NamedWorkflowArgs {
            args: serde_json::Value::Null,
            objective: description.to_string(),
            agent_budget: flag_budget,
            effort: flag_effort,
        });
    }
    if let Ok(args @ serde_json::Value::Object(_)) =
        serde_json::from_str::<serde_json::Value>(input)
    {
        let known: KnownLaunchArgs =
            serde_json::from_value(args.clone()).map_err(|error| error.to_string())?;
        let objective = known
            .objective
            .resolve(known.query)
            .unwrap_or_else(|| input.to_string());
        let json_budget = known.agent_budget.map(AgentBudget::into_inner);
        let json_effort = known
            .effort
            .map(|value| {
                let effort = value
                    .as_str()
                    .ok_or_else(|| "`effort` must be a string".to_string())?;
                WorkflowEffort::try_new(effort, effort_options).map(WorkflowEffort::into_inner)
            })
            .transpose()?;
        if flag_budget.is_some() && json_budget.is_some() {
            return Err("set `agent_budget` once, using either the slash flag or JSON".to_string());
        }
        if flag_effort.is_some() && json_effort.is_some() {
            return Err("set `effort` once, using either the slash flag or JSON".to_string());
        }
        return Ok(NamedWorkflowArgs {
            args,
            objective,
            agent_budget: flag_budget.or(json_budget),
            effort: flag_effort.or(json_effort),
        });
    }
    Ok(NamedWorkflowArgs {
        args: serde_json::json!({ "query": input, "objective": input }),
        objective: input.to_string(),
        agent_budget: flag_budget,
        effort: flag_effort,
    })
}

fn parse_named_workflow_flags<'a>(
    mut input: &'a str,
    effort_options: &[ReasoningEffortOption],
) -> Result<(Option<u64>, Option<ReasoningEffort>, &'a str), String> {
    let mut agent_budget = None;
    let mut effort = None;
    loop {
        if let Some((value, remaining)) = parse_leading_arg(input, "agent-budget")? {
            if agent_budget.is_some() {
                return Err("set `--agent-budget` once".to_string());
            }
            let budget = value
                .parse::<u64>()
                .map_err(|_| "`--agent-budget` must be a positive integer".to_string())?;
            agent_budget = Some(AgentBudget::try_new(budget)?.into_inner());
            input = remaining;
        } else if let Some((value, remaining)) = parse_leading_arg(input, "effort")? {
            if effort.is_some() {
                return Err("set `--effort` once".to_string());
            }
            effort = Some(WorkflowEffort::try_new(value, effort_options)?.into_inner());
            input = remaining;
        } else {
            return Ok((agent_budget, effort, input));
        }
    }
}

fn parse_leading_arg<'a>(input: &'a str, name: &str) -> Result<Option<(&'a str, &'a str)>, String> {
    let flag = format!("--{name}");
    let Some(rest) = input.strip_prefix(&flag) else {
        return Ok(None);
    };
    let value_input = if let Some(rest) = rest.strip_prefix('=') {
        rest
    } else if rest.is_empty() {
        return Err(format!("`{flag}` requires a value"));
    } else if rest.chars().next().is_some_and(char::is_whitespace) {
        rest.trim_start()
    } else {
        return Ok(None);
    };
    if value_input.is_empty() {
        return Err(format!("`{flag}` requires a value"));
    }
    let (value, remaining) = value_input
        .split_once(char::is_whitespace)
        .map_or((value_input, ""), |(value, input)| {
            (value, input.trim_start())
        });
    Ok(Some((value, remaining)))
}

