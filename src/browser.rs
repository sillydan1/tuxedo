//! Open a task's link in the user's web browser.
//!
//! A task carries a link via a `url:<target>` token. `$BROWSER` is honored
//! using the common convention: a colon-separated list of commands (the first
//! non-empty one is used), where `%s` — if present — is replaced by the URL;
//! otherwise the URL is appended as the final argument. Without `$BROWSER`,
//! the platform opener (`xdg-open` / `open` / `start`) is used.

use std::io;
use std::process::{Command, Stdio};

/// Find the link to open for a task line: the first non-empty `url:` value,
/// falling back to the first bare `http(s)://` token. A `url:` value without
/// a scheme (e.g. `url:example.com`) is treated as `https://`.
pub fn url_for_task(raw: &str) -> Option<String> {
    let tagged = raw
        .split_whitespace()
        .find_map(|token| token.strip_prefix("url:").filter(|value| !value.is_empty()));
    if let Some(value) = tagged {
        return Some(if value.contains("://") {
            value.to_string()
        } else {
            format!("https://{value}")
        });
    }
    raw.split_whitespace()
        .find(|token| token.starts_with("http://") || token.starts_with("https://"))
        .map(str::to_string)
}

/// Build the command that opens `url`. `browser_env` is the value of
/// `$BROWSER`, if any.
pub fn browser_command(browser_env: Option<&str>, url: &str) -> Command {
    let browser = browser_env
        .into_iter()
        .flat_map(|value| value.split(if cfg!(windows) { ';' } else { ':' }))
        .map(str::trim)
        .find(|cmd| !cmd.is_empty());
    match browser {
        Some(cmd) => shell_command(cmd, url),
        None => default_opener(url),
    }
}

/// Launch the browser detached from the TUI: stdio is discarded so the
/// browser can't scribble over the alternate screen, and the child is reaped
/// on a background thread so it never lingers as a zombie.
pub fn open(url: &str) -> io::Result<()> {
    let browser = std::env::var("BROWSER").ok();
    let mut child = browser_command(browser.as_deref(), url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(not(windows))]
fn shell_command(cmd: &str, url: &str) -> Command {
    // The URL is passed as a positional parameter rather than spliced into
    // the script, so shell metacharacters in it are never interpreted.
    let script = if cmd.contains("%s") {
        cmd.replace("%s", "\"$1\"")
    } else {
        format!("{cmd} \"$1\"")
    };
    let mut command = Command::new("sh");
    command.arg("-c").arg(script).arg("tuxedo-browser").arg(url);
    command
}

#[cfg(windows)]
fn shell_command(cmd: &str, url: &str) -> Command {
    let mut parts = cmd.split_whitespace();
    let program = parts.next().unwrap_or(cmd);
    let mut command = Command::new(program);
    let mut substituted = false;
    for part in parts {
        if part.contains("%s") {
            substituted = true;
            command.arg(part.replace("%s", url));
        } else {
            command.arg(part);
        }
    }
    if !substituted {
        command.arg(url);
    }
    command
}

fn default_opener(url: &str) -> Command {
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut command = Command::new("xdg-open");
    command.arg(url);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect()
    }

    #[test]
    fn url_tag_is_found() {
        assert_eq!(
            url_for_task("(A) read docs url:https://example.com/a?b=c +work"),
            Some("https://example.com/a?b=c".to_string())
        );
    }

    #[test]
    fn url_tag_without_scheme_defaults_to_https() {
        assert_eq!(
            url_for_task("read url:example.com"),
            Some("https://example.com".to_string())
        );
    }

    #[test]
    fn url_tag_wins_over_bare_url() {
        assert_eq!(
            url_for_task("see http://a.test url:https://b.test"),
            Some("https://b.test".to_string())
        );
    }

    #[test]
    fn bare_url_is_fallback() {
        assert_eq!(
            url_for_task("see https://a.test today"),
            Some("https://a.test".to_string())
        );
    }

    #[test]
    fn empty_url_tag_and_no_link_yield_none() {
        assert_eq!(url_for_task("nothing url: here"), None);
        assert_eq!(url_for_task("plain task"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn browser_env_appends_url_as_positional_arg() {
        let cmd = browser_command(Some("firefox --new-tab"), "https://x.test/?a=1&b=2");
        assert_eq!(cmd.get_program(), "sh");
        assert_eq!(
            args(&cmd),
            vec![
                "-c",
                "firefox --new-tab \"$1\"",
                "tuxedo-browser",
                "https://x.test/?a=1&b=2"
            ]
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn browser_env_substitutes_percent_s_and_uses_first_entry() {
        let cmd = browser_command(Some(":chromium --app=%s:firefox"), "https://x.test");
        assert_eq!(args(&cmd)[1], "chromium --app=\"$1\"");
    }

    #[test]
    fn missing_browser_env_uses_platform_opener() {
        let cmd = browser_command(None, "https://x.test");
        assert!(args(&cmd).contains(&"https://x.test".to_string()));
        let cmd = browser_command(Some(""), "https://x.test");
        assert!(args(&cmd).contains(&"https://x.test".to_string()));
    }
}
