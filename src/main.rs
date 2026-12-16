#![forbid(unsafe_code)]

use anyhow::Result;

use cloud_cli::{api, config, smoke, tui};

const HELP: &str = "\
cloud-cli — TUI client for personal cloud storage

Usage:
  cloud-cli              launch the TUI
  cloud-cli --help       show this help
  cloud-cli --version    print the version

Environment:
  CLOUD_SMOKE=1          run the network smoke test instead of the TUI
";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Run,
    Help,
    Version,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let Some(arg) = args.next() else {
        return Ok(Command::Run);
    };

    let command = match arg.as_str() {
        "-h" | "--help" => Command::Help,
        "-V" | "--version" => Command::Version,
        other => return Err(format!("unexpected argument '{other}'")),
    };

    match args.next() {
        None => Ok(command),
        Some(extra) => Err(format!("unexpected argument '{extra}'")),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    match parse_args(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            print!("{HELP}");
            return Ok(());
        }
        Ok(Command::Version) => {
            println!("cloud-cli {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Ok(Command::Run) => {}
        Err(message) => {
            eprintln!("error: {message}\n\n{HELP}");
            std::process::exit(2);
        }
    }

    // Smoke-тест сетевого слоя: $env:CLOUD_SMOKE = "1".
    if std::env::var_os("CLOUD_SMOKE").is_some() {
        return smoke::run().await;
    }

    let config = config::AppConfig::load()?;
    let client = api::ApiClient::new(config.base_url.clone())?;
    tui::run(config, client).await
}

#[cfg(test)]
mod tests {
    use super::{Command, parse_args};

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn no_args_runs_the_tui() {
        assert_eq!(parse(&[]), Ok(Command::Run));
    }

    #[test]
    fn help_and_version_flags_are_recognized() {
        assert_eq!(parse(&["--help"]), Ok(Command::Help));
        assert_eq!(parse(&["-h"]), Ok(Command::Help));
        assert_eq!(parse(&["--version"]), Ok(Command::Version));
        assert_eq!(parse(&["-V"]), Ok(Command::Version));
    }

    #[test]
    fn unknown_or_extra_arguments_are_rejected() {
        assert!(parse(&["--wat"]).is_err());
        assert!(parse(&["--help", "extra"]).is_err());
    }
}
