mod flummux;
mod picker;

use flummux::SortBy;
use std::{env, os::unix::process::CommandExt, process::Command};

fn main() {
    let args = env::args_os().skip(1);
    let sort = parse_args(args.map(|a| a.to_string_lossy().into_owned()));
    // The terminal is restored once pick() returns.
    let result = match sort.map(picker::pick) {
        Ok(Ok(Some(action))) => flummux::launch(action),
        Ok(Ok(None)) if flummux::inside() => return,
        Ok(Ok(None)) => return exec_shell(),
        Ok(Err(e)) => Err(e.to_string()),
        Err(e) => Err(e),
    };
    if let Err(e) = result {
        eprintln!("clarify: {e}");
        if flummux::inside() {
            std::process::exit(1);
        }
        // Keep the terminal open and the error readable.
        exec_shell();
    }
}

/// The order `--sort-by` asks for, the only option there is.
fn parse_args(mut args: impl Iterator<Item = String>) -> Result<SortBy, String> {
    let mut sort = SortBy::Latest;
    while let Some(arg) = args.next() {
        let value = match arg.strip_prefix("--sort-by=") {
            Some(value) => Some(value.to_string()),
            None if arg == "--sort-by" => args.next(),
            None => return Err(format!("unknown argument: {arg}")),
        };
        sort = match value.as_deref() {
            Some("alphabetic") => SortBy::Alphabetic,
            Some("latest") => SortBy::Latest,
            _ => return Err("--sort-by takes alphabetic or latest".into()),
        };
    }
    Ok(sort)
}

/// Become a plain login shell. Only returns by exiting, on failure.
fn exec_shell() {
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let err = Command::new(&shell).arg("-l").exec();
    eprintln!("clarify: cannot run {shell}: {err}");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<SortBy, String> {
        parse_args(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn reads_the_sort_order() {
        assert_eq!(parse(&[]), Ok(SortBy::Latest));
        assert_eq!(parse(&["--sort-by", "latest"]), Ok(SortBy::Latest));
        assert_eq!(parse(&["--sort-by", "alphabetic"]), Ok(SortBy::Alphabetic));
        assert_eq!(parse(&["--sort-by=alphabetic"]), Ok(SortBy::Alphabetic));
    }

    #[test]
    fn refuses_other_arguments() {
        for args in [
            &["--sort-by"][..],
            &["--sort-by", "size"],
            &["--sort"],
            &["x"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }
}
