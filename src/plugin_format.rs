//! `edgegauge.plugin/v1`: what a plugin prints (exec channel) or writes to `metrics.d` (file channel).
//! Both channels send the same [`Report`].

use std::collections::BTreeSet;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The value of `schema` in a report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum PluginSchema {
    #[default]
    #[serde(rename = "edgegauge.plugin/v1")]
    V1,
}

/// The state of an item, and of the whole machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Ok,
    Attention,
    Problem,
}

/// A text in both languages of the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Localized {
    pub en: String,
    #[serde(rename = "pt-BR")]
    pub pt_br: String,
}

/// The unit of a number. The names match the suffixes of the API's field names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Count,
    Pct,
    Bytes,
    BytesPerS,
    S,
    Ms,
    C,
    Mhz,
    V,
    A,
    W,
    Wh,
}

/// A typed value. A value that could not be read is `null` in place of this object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Value {
    Number { number: f64, unit: Unit },
    Boolean { boolean: bool },
    Text { text: Localized },
}

/// One figure of a plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Stable: history and problems refer to it. `[a-z0-9_]`, at most 64.
    #[schemars(regex(pattern = r"^[a-z0-9_]{1,64}$"))]
    pub id: String,
    pub label: Localized,
    pub value: Option<Value>,
    /// Only the plugin knows its device's limits, so it decides this.
    pub state: State,
}

/// A figure the agent computes from the history, once per local day. The plugin keeps no state.
///
/// The result shows up as one more item of the plugin, with `id` and `label` as declared here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Sum {
    /// Integral over the day of the item `power` (unit `w`), in `wh`.
    DailyEnergy {
        #[schemars(regex(pattern = r"^[a-z0-9_]{1,64}$"))]
        id: String,
        label: Localized,
        power: String,
    },
    /// Seconds of the day during which the item `item` was above the item `limit` (same unit) and,
    /// where `while` names one, the boolean item was true.
    DailyTimeAbove {
        #[schemars(regex(pattern = r"^[a-z0-9_]{1,64}$"))]
        id: String,
        label: Localized,
        item: String,
        limit: String,
        /// A boolean item of this report: only the moments at which it is true count.
        #[serde(rename = "while", default, skip_serializing_if = "Option::is_none")]
        only_while: Option<String>,
    },
}

impl Sum {
    pub fn id(&self) -> &str {
        match self {
            Sum::DailyEnergy { id, .. } | Sum::DailyTimeAbove { id, .. } => id,
        }
    }

    pub fn label(&self) -> &Localized {
        match self {
            Sum::DailyEnergy { label, .. } | Sum::DailyTimeAbove { label, .. } => label,
        }
    }
}

/// One plugin's report.
///
/// ```
/// # use edgegauge::plugin_format::Report;
/// let json = br#"{"schema":"edgegauge.plugin/v1","id":"phone",
///   "title":{"en":"Phone","pt-BR":"Celular"},"items":[]}"#;
/// assert_eq!(Report::parse(json).unwrap().id, "phone");
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: PluginSchema,
    /// `[a-z0-9_-]`, at most 64.
    #[schemars(regex(pattern = r"^[a-z0-9_-]{1,64}$"))]
    pub id: String,
    pub title: Localized,
    /// How long a file in `metrics.d` stays valid after it was written. Required there, ignored for exec.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub ttl_s: Option<u32>,
    pub items: Vec<Item>,
    #[serde(default)]
    pub sums: Vec<Sum>,
}

/// Why a report was refused. The text names the offending value and what was expected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatError(pub String);

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FormatError {}

pub fn is_plugin_id(id: &str) -> bool {
    is_id(id, |c| c == '_' || c == '-')
}

pub fn is_item_id(id: &str) -> bool {
    is_id(id, |c| c == '_')
}

fn is_id(id: &str, extra: impl Fn(char) -> bool) -> bool {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || extra(c);
    (1..=64).contains(&id.len()) && id.chars().all(allowed)
}

fn refuse(message: String) -> Result<(), FormatError> {
    Err(FormatError(message))
}

impl Report {
    /// Reads and checks a report, the one way both channels accept one.
    pub fn parse(json: &[u8]) -> Result<Report, FormatError> {
        let report: Report =
            serde_json::from_slice(json).map_err(|e| FormatError(e.to_string()))?;
        report.check()?;
        Ok(report)
    }

    pub fn check(&self) -> Result<(), FormatError> {
        if !is_plugin_id(&self.id) {
            return refuse(format!(
                "plugin id {:?}: expected [a-z0-9_-]{{1,64}}",
                self.id
            ));
        }
        if self.ttl_s == Some(0) {
            return refuse("ttl_s 0: expected 1 or more seconds".to_owned());
        }
        self.check_ids()?;
        self.sums.iter().try_for_each(|sum| self.check_sum(sum))
    }

    fn check_ids(&self) -> Result<(), FormatError> {
        let items = self.items.iter().map(|item| item.id.as_str());
        let mut seen = BTreeSet::new();
        for id in items.chain(self.sums.iter().map(Sum::id)) {
            if !is_item_id(id) {
                return refuse(format!("item id {id:?}: expected [a-z0-9_]{{1,64}}"));
            }
            if !seen.insert(id) {
                return refuse(format!("item id {id:?}: expected it only once"));
            }
        }
        Ok(())
    }

    fn check_sum(&self, sum: &Sum) -> Result<(), FormatError> {
        match sum {
            Sum::DailyEnergy { power, .. } => match self.number_unit(power)? {
                Some(Unit::W) | None => Ok(()),
                Some(unit) => refuse(format!("item {power:?} has unit {unit:?}: expected w")),
            },
            Sum::DailyTimeAbove {
                id,
                item,
                limit,
                only_while,
                ..
            } => {
                self.check_same_unit(item, limit)?;
                let flag = only_while.as_ref();
                flag.map_or(Ok(()), |flag| self.check_boolean(id, flag))
            }
        }
    }

    fn check_same_unit(&self, item: &str, limit: &str) -> Result<(), FormatError> {
        match (self.number_unit(item)?, self.number_unit(limit)?) {
            (Some(a), Some(b)) if a != b => refuse(format!(
                "items {item:?} and {limit:?} have units {a:?} and {b:?}: expected the same"
            )),
            _ => Ok(()),
        }
    }

    /// `while` names a boolean item. One whose value cannot be read passes, as a number does.
    fn check_boolean(&self, sum: &str, flag: &str) -> Result<(), FormatError> {
        let found = self.items.iter().find(|item| item.id == flag);
        let wanted = match found.map(|item| &item.value) {
            Some(None | Some(Value::Boolean { .. })) => return Ok(()),
            Some(Some(_)) => "a boolean item",
            None => "an item id",
        };
        refuse(format!("sum {sum:?}: while {flag:?}: expected {wanted}"))
    }

    /// The unit of the numeric item `id`; `None` while its value cannot be read.
    fn number_unit(&self, id: &str) -> Result<Option<Unit>, FormatError> {
        let item = self.items.iter().find(|item| item.id == id);
        let item =
            item.ok_or_else(|| FormatError(format!("sum of {id:?}: expected an item id")))?;
        match item.value {
            Some(Value::Number { unit, .. }) => Ok(Some(unit)),
            None => Ok(None),
            Some(_) => Err(FormatError(format!(
                "sum of {id:?}: expected a number item"
            ))),
        }
    }
}

#[cfg(test)]
mod tests;
