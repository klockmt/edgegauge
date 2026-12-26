//! The JSON Schemas of the API and of the plugin format, generated from the types.
//! `edgegauge schema schema/` writes the committed files.

use std::io;
use std::path::Path;

use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::Value;

use crate::api::{BlockDevices, Capabilities, HistoryAnswer, Machines, Status};
use crate::plugin_format::Report;

/// What the agent sends: every field is always there.
fn sent<T: JsonSchema>() -> Value {
    let settings = SchemaSettings::draft2020_12().for_serialize();
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// What the agent accepts: a field with a default may be left out.
fn accepted<T: JsonSchema>() -> Value {
    let settings = SchemaSettings::draft2020_12();
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// Every schema under its file name without `.json`.
pub fn documents() -> [(&'static str, Value); 6] {
    [
        ("block-devices", sent::<BlockDevices>()),
        ("capabilities", sent::<Capabilities>()),
        ("history", sent::<HistoryAnswer>()),
        ("machines", sent::<Machines>()),
        ("plugin", accepted::<Report>()),
        ("status", sent::<Status>()),
    ]
}

/// The text of a committed schema file.
pub fn text(schema: &Value) -> String {
    let mut text = serde_json::to_string_pretty(schema).expect("a schema is plain JSON");
    text.push('\n');
    text
}

/// Writes one file per document into `dir`.
pub fn write(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    documents().iter().try_for_each(|(name, schema)| {
        std::fs::write(dir.join(format!("{name}.json")), text(schema))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn document(name: &str) -> Value {
        let found = documents().into_iter().find(|(n, _)| *n == name);
        found.expect("a document of this name").1
    }

    #[test]
    fn requires_every_field_the_agent_sends() {
        let status = document("status");
        let memory = &status["$defs"]["Memory"];
        assert_eq!(memory["required"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn lets_a_plugin_leave_out_what_has_a_default() {
        let required = document("plugin")["required"].to_string();
        assert!(required.contains("items"), "{required}");
        assert!(
            !required.contains("sums") && !required.contains("ttl_s"),
            "{required}"
        );
    }

    #[test]
    fn states_the_limits_that_the_agent_checks_in_a_report() {
        let plugin = document("plugin");
        assert_eq!(plugin["properties"]["id"]["pattern"], "^[a-z0-9_-]{1,64}$");
        assert_eq!(plugin["properties"]["ttl_s"]["minimum"], 1);
        assert_eq!(
            plugin["$defs"]["Item"]["properties"]["id"]["pattern"],
            "^[a-z0-9_]{1,64}$"
        );
        for sum in plugin["$defs"]["Sum"]["oneOf"].as_array().unwrap() {
            assert_eq!(sum["properties"]["id"]["pattern"], "^[a-z0-9_]{1,64}$");
        }
    }

    #[test]
    fn writes_a_file_per_document() {
        let dir = TempDir::new("schema");
        write(dir.path()).unwrap();
        for (name, schema) in documents() {
            let file = dir.path().join(format!("{name}.json"));
            assert_eq!(std::fs::read_to_string(file).unwrap(), text(&schema));
        }
    }
}
