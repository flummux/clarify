mod flummux;
mod picker;

use std::{env, os::unix::process::CommandExt, process::Command};

fn main() {
    // The terminal is restored once pick() returns.
    let result = match picker::pick() {
        Ok(Some(action)) => flummux::launch(action),
        Ok(None) if flummux::inside() => return,
        Ok(None) => return exec_shell(),
        Err(e) => Err(e.to_string()),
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

/// Become a plain login shell. Only returns by exiting, on failure.
fn exec_shell() {
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let err = Command::new(&shell).arg("-l").exec();
    eprintln!("clarigy: cannot run {shell}: {err}");
    std::process::exit(1);
}
