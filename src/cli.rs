//! The command line.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

pub const USAGE: &str = "\
edgegauge: read-only monitoring agent

  edgegauge serve [options]   read the machine, serve the API and the page
      --config <file>         configuration (default: none, built-in values)
      --address <ip|tailnet>  where to listen (default: 127.0.0.1); `tailnet` follows the
                              addresses of tailscale0; the port is in the config
      --demo <dir>            answer from the fixtures in <dir> instead of the machine
      --demo-state <name>     which status-<name>.json the demo shows (default: ok)

On a machine with systemd and Tailscale, as root (DRY_RUN=1 only shows what would be done):
  edgegauge setup [--cache <size>] [--beta | --stable] [--from <dir>]
                              install it, or adjust what is installed; <size> is the most the
                              history takes, from 1MB to 1GB (default)
  edgegauge update [--beta | --stable]
                              get the newest version; goes back by itself if it does not work
  edgegauge remove [--all]    uninstall it; --all deletes the history and the configuration too
  edgegauge hub [--off]       make this machine the hub, or not the hub any more
  edgegauge hub <machine>     without root: choose another machine as the hub, over ssh; it takes
                              the list and the copies of the one before
  edgegauge device add [<machine>] [--cache <size>]
                              on the hub: follow a machine; without a name, choose from a list
  edgegauge device remove <machine>
  edgegauge device list

  edgegauge schema <dir>      write the JSON Schemas into <dir>
  edgegauge version
  edgegauge help              this text, also after any command as --help or -h
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Serve(ServeOptions),
    Schema(PathBuf),
    /// The words for `install.sh`, which reads them itself.
    Manage(Vec<String>),
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServeOptions {
    pub config: Option<PathBuf>,
    pub listen: Listen,
    pub demo: Option<DemoOptions>,
}

/// Never a wildcard: the server is only reachable where it was told to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listen {
    One(IpAddr),
    /// The addresses Tailscale gives the machine, whenever it has them.
    Tailnet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoOptions {
    pub dir: PathBuf,
    pub state: String,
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
    // Before anything else: `schema --help` must not write into a directory of that name.
    if words.iter().any(|word| matches!(*word, "--help" | "-h")) {
        return Ok(Command::Help);
    }
    match words.as_slice() {
        ["serve", flags @ ..] => serve(flags).map(Command::Serve),
        ["schema", dir] => Ok(Command::Schema(PathBuf::from(dir))),
        ["schema", ..] => Err(UsageError("schema: expected `schema <dir>`".to_owned())),
        ["setup" | "update" | "remove" | "hub" | "device", ..] => {
            Ok(Command::Manage(args.to_vec()))
        }
        ["version" | "--version" | "-V"] => Ok(Command::Version),
        [] | ["help"] => Ok(Command::Help),
        _ => Err(UsageError(format!(
            "arguments {words:?}: expected a command that `edgegauge help` lists"
        ))),
    }
}

/// Takes `--name value` out of the flags.
fn take<'a>(flags: &mut Vec<&'a str>, name: &str) -> Result<Option<&'a str>, UsageError> {
    let Some(at) = flags.iter().position(|flag| *flag == name) else {
        return Ok(None);
    };
    if at + 1 >= flags.len() {
        return Err(UsageError(format!("{name}: expected a value after it")));
    }
    Ok(flags.drain(at..at + 2).nth(1))
}

fn address(text: Option<&str>) -> Result<Listen, UsageError> {
    let text = match text {
        None => return Ok(Listen::One(IpAddr::V4(Ipv4Addr::LOCALHOST))),
        Some("tailnet") => return Ok(Listen::Tailnet),
        Some(text) => text,
    };
    let parsed: Option<IpAddr> = text.parse().ok();
    let one = parsed.filter(|ip| !ip.to_canonical().is_unspecified());
    one.map(Listen::One).ok_or_else(|| {
        UsageError(format!(
            "--address {text:?}: expected `tailnet` or the IP address of one interface, not a \
             wildcard"
        ))
    })
}

fn serve(flags: &[&str]) -> Result<ServeOptions, UsageError> {
    let mut flags = flags.to_vec();
    let config = take(&mut flags, "--config")?.map(PathBuf::from);
    let listen = address(take(&mut flags, "--address")?)?;
    let dir = take(&mut flags, "--demo")?;
    let state = take(&mut flags, "--demo-state")?;
    if let Some(left) = flags.first() {
        return Err(UsageError(format!("serve: unexpected argument {left:?}")));
    }
    Ok(ServeOptions {
        config,
        listen,
        demo: demo(dir, state)?,
    })
}

fn demo(dir: Option<&str>, state: Option<&str>) -> Result<Option<DemoOptions>, UsageError> {
    if dir.is_none() && state.is_some() {
        return Err(UsageError(
            "--demo-state: expected --demo as well".to_owned(),
        ));
    }
    Ok(dir.map(|dir| DemoOptions {
        dir: PathBuf::from(dir),
        state: state.unwrap_or("ok").to_owned(),
    }))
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

    fn options(line: &str) -> ServeOptions {
        match read(line) {
            Ok(Command::Serve(options)) => options,
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn reads_every_command() {
        assert_eq!(read("schema out"), Ok(Command::Schema("out".into())));
        assert_eq!(read("--version"), Ok(Command::Version));
        assert_eq!(read(""), Ok(Command::Help));
        let words = ["device", "add", "phone", "--cache", "500MB"].map(str::to_owned);
        let manage = Command::Manage(words.to_vec());
        assert_eq!(read("device add phone --cache 500MB"), Ok(manage));
    }

    #[test]
    fn gives_help_after_any_command() {
        for line in [
            "--help",
            "-h",
            "serve --help",
            "serve -h",
            "serve --demo fx --help",
            "schema --help",
            "schema -h",
            "version --help",
        ] {
            assert_eq!(read(line), Ok(Command::Help), "{line}");
        }
    }

    fn one(address: &str) -> Listen {
        Listen::One(address.parse().unwrap())
    }

    #[test]
    fn follows_the_tailnet_when_asked() {
        assert_eq!(options("serve --address tailnet").listen, Listen::Tailnet);
    }

    #[test]
    fn listens_on_loopback_by_default() {
        let plain = options("serve");
        assert_eq!(plain.listen, one("127.0.0.1"));
        assert_eq!((plain.config, plain.demo), (None, None));
    }

    #[test]
    fn reads_the_serve_options_in_any_order() {
        let all = options("serve --demo-state problem --address ::1 --demo fx --config c.toml");
        assert_eq!(all.config, Some("c.toml".into()));
        assert_eq!(all.listen, one("::1"));
        let demo = all.demo.unwrap();
        assert_eq!((demo.dir, demo.state.as_str()), ("fx".into(), "problem"));
        assert_eq!(options("serve --demo fx").demo.unwrap().state, "ok");
    }

    #[test]
    fn never_takes_a_wildcard_address() {
        for address in ["0.0.0.0", "::", "::ffff:0.0.0.0", "localhost", "1.2.3"] {
            let error = read(&format!("serve --address {address}")).unwrap_err();
            assert!(error.0.contains(address), "{error}");
        }
    }

    #[test]
    fn names_what_it_did_not_understand() {
        for (line, wanted) in [
            ("schema", "<dir>"),
            ("serve --config", "--config: expected a value"),
            ("serve --port 1", "\"--port\""),
            ("serve --demo a --demo b", "\"--demo\""),
            ("serve --demo-state ok", "expected --demo"),
        ] {
            let error = read(line).unwrap_err().to_string();
            assert!(error.contains(wanted), "{line}: {error}");
        }
    }
}
