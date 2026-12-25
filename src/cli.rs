//! The command line.

use std::fmt;
use std::path::PathBuf;

pub const USAGE: &str = "\
edgegauge: read-only monitoring agent

  edgegauge schema <dir>   write the JSON Schemas into <dir>
  edgegauge version
  edgegauge help
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Schema(PathBuf),
    Version,
    Help,
}

/// What is wrong with the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError(pub String);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

/// Reads the arguments that follow the program's name.
pub fn parse(args: &[String]) -> Result<Command, UsageError> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["schema", dir] => Ok(Command::Schema(PathBuf::from(dir))),
        ["version" | "--version" | "-V"] => Ok(Command::Version),
        [] | ["help" | "--help" | "-h"] => Ok(Command::Help),
        _ => Err(UsageError(format!(
            "arguments {words:?}: expected `schema <dir>`, `version` or `help`"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Command, UsageError> {
        parse(
            &line
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn reads_every_command() {
        assert_eq!(read("schema out"), Ok(Command::Schema("out".into())));
        assert_eq!(read("--version"), Ok(Command::Version));
        assert_eq!(read(""), Ok(Command::Help));
    }

    #[test]
    fn names_what_it_did_not_understand() {
        let error = read("schema").unwrap_err().to_string();
        assert!(
            error.contains("schema") && error.contains("<dir>"),
            "{error}"
        );
    }
}
