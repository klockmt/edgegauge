use std::process::ExitCode;

use edgegauge::cli::{self, Command};
use edgegauge::{schema, serve};

fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    match cli::parse(args)? {
        Command::Serve(options) => {
            let mut runtime = tokio::runtime::Builder::new_current_thread();
            runtime
                .enable_all()
                .build()?
                .block_on(serve::serve(&options))?;
        }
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
