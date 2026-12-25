use std::process::ExitCode;

use edgegauge::cli::{self, Command, ServeOptions};
use edgegauge::{log, plugins, schema, serve};

fn run_server(options: &ServeOptions) -> Result<(), Box<dyn std::error::Error>> {
    // Before anything is started, so that what a plugin leaves behind comes to us and is ended.
    // The agent starts nothing but plugins.
    if let Err(error) = plugins::adopt_orphans() {
        log::error("plugin_reaper_unavailable", &error);
    }
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    runtime
        .enable_all()
        .build()?
        .block_on(serve::serve(options))
}

fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    match cli::parse(args)? {
        Command::Serve(options) => run_server(&options)?,
        Command::Schema(dir) => schema::write(&dir)?,
        Command::Version => println!("edgegauge {}", env!("CARGO_PKG_VERSION")),
        Command::Help => print!("{}", cli::USAGE),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("edgegauge: {error}");
            ExitCode::FAILURE
        }
    }
}
