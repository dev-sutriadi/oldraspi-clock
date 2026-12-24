//! Starting with the desktop: a line in IceWM's startup script.

use std::{fs, io, os::unix::fs::PermissionsExt, path::PathBuf};

const MARK: &str = "# rclock";

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join(".icewm/startup"))
}

pub fn enabled() -> bool {
    path()
        .and_then(|p| fs::read_to_string(p).ok())
        .is_some_and(|t| t.lines().any(|l| l.ends_with(MARK)))
}

/// Adds or removes the line, leaving everything else as it was.
fn edit(old: &str, on: bool, program: &str) -> String {
    let mut text: String = old
        .lines()
        .filter(|l| !l.ends_with(MARK))
        .map(|l| format!("{l}\n"))
        .collect();
    if on {
        if text.is_empty() {
            text.push_str("#!/bin/sh\n");
        }
        let quoted = program.replace('\'', "'\\''");
        text.push_str(&format!("'{quoted}' --background & {MARK}\n"));
    }
    text
}

pub fn set(on: bool) -> io::Result<()> {
    let p = path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME tidak diset"))?;
    let old = match fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let program = std::env::current_exe()?;
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&p, edit(&old, on, &program.to_string_lossy()))?;
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_other_lines() {
        let old = "#!/bin/sh\nrdesk &\n";
        let on = edit(old, true, "/usr/bin/rclock");
        assert_eq!(
            on,
            "#!/bin/sh\nrdesk &\n'/usr/bin/rclock' --background & # rclock\n"
        );
        assert_eq!(edit(&on, true, "/usr/bin/rclock"), on);
        assert_eq!(edit(&on, false, ""), old);
    }
}
