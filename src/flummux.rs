//! Everything that talks to the `flummux` binary.

use std::{
    env,
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
    process::Command,
};

/// Session option that marks ephemeral sessions, so the picker can hide them.
const EPHEMERAL_TAG: &str = "@picker-ephemeral";

/// First program of an ephemeral session (`$0` is the flummux binary).
///
/// `destroy-unattached` ends a session at once if nobody is attached, so it
/// waits (up to 5 s) for the client. It runs in the new session rather than in
/// the picker because switching away from another ephemeral session ends that
/// one, and the picker with it.
const EPHEMERAL_INIT: &str = r##"
"$0" set-option @picker-ephemeral 1
n=0
while [ "$("$0" display-message -p '#{session_attached}')" = 0 ] && [ $n -lt 50 ]; do
    sleep 0.1
    n=$((n + 1))
done
"$0" set-option destroy-unattached on
exec "${SHELL:-/bin/sh}" -l
"##;

#[derive(Debug, PartialEq)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub windows: u32,
    pub attached: bool,
    pub ephemeral: bool,
}

#[derive(Debug)]
pub enum Action {
    Ephemeral,
    /// A new stored session; without a name flummux numbers it.
    Stored(Option<String>),
    /// An existing session, by id.
    Attach(String),
}

pub fn inside() -> bool {
    env::var_os("FLUMMUX").is_some()
}

/// `flummux` from `PATH`, else where `cargo install` puts it: a terminal may
/// start the picker without the `PATH` a login shell sets up.
fn binary() -> PathBuf {
    let on_path = env::var_os("PATH").and_then(|path| {
        env::split_paths(&path)
            .map(|dir| dir.join("flummux"))
            .find(|candidate| candidate.is_file())
    });
    on_path.unwrap_or_else(|| {
        env::home_dir()
            .unwrap_or_default()
            .join(".cargo/bin/flummux")
    })
}

/// Run flummux, returning its stdout, or its error message.
fn run<S: AsRef<OsStr>>(args: &[S]) -> Result<String, String> {
    let out = Command::new(binary())
        .args(args)
        .output()
        .map_err(|e| format!("cannot run flummux: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Every session, ephemeral ones included.
pub fn list_sessions() -> Result<Vec<Session>, String> {
    let format = format!(
        "#{{session_id}}\t#{{session_windows}}\t#{{session_attached}}\t#{{{EPHEMERAL_TAG}}}\t#{{session_name}}"
    );
    match run(&["list-sessions", "-F", &format]) {
        Ok(out) => Ok(out.lines().filter_map(parse_session).collect()),
        Err(e) if e.contains("no server running") => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn parse_session(line: &str) -> Option<Session> {
    let mut f = line.splitn(5, '\t');
    Some(Session {
        id: f.next()?.to_string(),
        windows: f.next()?.parse().ok()?,
        attached: f.next()? != "0",
        ephemeral: !f.next()?.is_empty(),
        name: f.next()?.to_string(),
    })
}

pub fn rename(id: &str, name: &str) -> Result<(), String> {
    run(&["rename-session", "-t", id, name]).map(drop)
}

pub fn kill(id: &str) -> Result<(), String> {
    run(&["kill-session", "-t", id]).map(drop)
}

/// Carry out `action`. Outside flummux this returns when the client exits.
pub fn launch(action: Action) -> Result<(), String> {
    if inside() {
        return switch(action);
    }
    let bin = binary();
    let mut cmd = Command::new(&bin);
    match &action {
        Action::Attach(id) => cmd.args(["attach", "-t", id]),
        new => cmd.arg("new").args(new_args(new, &bin)),
    };
    let status = cmd
        .status()
        .map_err(|e: io::Error| format!("cannot run flummux: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("flummux failed ({status})"))
    }
}

/// Inside flummux: move the current client instead of nesting another.
fn switch(action: Action) -> Result<(), String> {
    let id = match action {
        Action::Attach(id) => id,
        new => {
            let bin = binary();
            let mut args: Vec<String> = vec!["new".into()];
            // `new` ignores $FLUMMUX, so name the server this pane belongs to.
            if let Some(server) = env::var("FLUMMUX").ok().as_deref().and_then(server_name) {
                args.extend(["-L".into(), server]);
            }
            args.extend(["-d", "-P", "-F", "#{session_id}"].map(String::from));
            args.extend(new_args(&new, &bin));
            run(&args)?.trim().to_string()
        }
    };
    run(&["switch-client", "-t", &id]).map(drop)
}

/// The arguments of `flummux new` that make the session `action` asks for.
fn new_args(action: &Action, bin: &Path) -> Vec<String> {
    match action {
        Action::Ephemeral => vec![
            "--".into(),
            "/bin/sh".into(),
            "-c".into(),
            EPHEMERAL_INIT.into(),
            bin.to_string_lossy().into_owned(),
        ],
        Action::Stored(Some(name)) => vec!["-A".into(), "-s".into(), name.clone()],
        Action::Stored(None) | Action::Attach(_) => Vec::new(),
    }
}

/// The `-L` name in `$FLUMMUX`, which is `SOCKET_PATH,PID`.
fn server_name(var: &str) -> Option<String> {
    let (socket, _pid) = var.rsplit_once(',')?;
    Some(Path::new(socket).file_name()?.to_str()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_listing_line() {
        let s = parse_session("$3\t2\t1\t\tmy work").unwrap();
        assert_eq!((s.id.as_str(), s.name.as_str()), ("$3", "my work"));
        assert_eq!((s.windows, s.attached, s.ephemeral), (2, true, false));
        assert!(parse_session("$4\t1\t0\t1\t0").unwrap().ephemeral);
        assert_eq!(parse_session("garbage"), None);
    }

    #[test]
    fn reads_the_server_name() {
        assert_eq!(server_name("/tmp/f-501/work,42").as_deref(), Some("work"));
        assert_eq!(server_name("nonsense"), None);
    }

    #[test]
    fn init_script_sets_the_tag_the_listing_reads() {
        assert!(EPHEMERAL_INIT.contains(EPHEMERAL_TAG));
    }
}
