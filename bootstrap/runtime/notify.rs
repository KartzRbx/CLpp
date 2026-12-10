//! `@clpp.notify`: talking to the person at the machine outside the terminal.
//!
//! - `send` shows a notification card (a toast in the corner of Windows,
//!   `notify-send` on Linux, Notification Center on macOS). It does not wait.
//! - `alert` and `ask` open a small window and wait for a click.
//! - `beep` plays the system sound.
//!
//! With CLPP_NOTIFY=print every call writes a line to the terminal instead.
//!
//! Texts reach the helper programs as arguments or environment variables,
//! never inside a script, so quotes in a message cannot run anything.

use super::SVal;

pub fn call(member: &str, args: &[SVal], name: &str) -> Result<SVal, String> {
    let text = |i: usize| -> Result<String, String> {
        match args.get(i) {
            Some(SVal::Str(s)) => Ok(s.clone()),
            Some(v) => Err(format!("{}: expected a string, got {}", name, v.type_name())),
            None => Err(format!("{}: missing argument {}", name, i + 1)),
        }
    };
    // CLPP_NOTIFY=print writes to the terminal instead: for tests, servers
    // and the examples of the site.
    if std::env::var("CLPP_NOTIFY").map_or(false, |v| v == "print") {
        return Ok(match member {
            "send" | "alert" | "ask" => {
                println!("[{}] {}: {}", member, text(0)?, text(1)?);
                if member == "ask" { SVal::Bool(false) } else { SVal::Null }
            }
            "beep" => {
                println!("[beep]");
                SVal::Null
            }
            _ => return Err(format!("notify has no member '{}'", member)),
        });
    }
    Ok(match member {
        "send" => {
            send(&text(0)?, &text(1)?);
            SVal::Null
        }
        "alert" => {
            dialog(&text(0)?, &text(1)?, false);
            SVal::Null
        }
        "ask" => SVal::Bool(dialog(&text(0)?, &text(1)?, true)),
        "beep" => {
            beep();
            SVal::Null
        }
        _ => return Err(format!("notify has no member '{}'", member)),
    })
}

/// Starts a helper program without a console window and without waiting.
#[cfg(not(target_arch = "wasm32"))]
fn start(mut cmd: std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Ok(mut child) = cmd.spawn() {
        // Collects the finished helper so it does not linger.
        std::thread::spawn(move || child.wait());
    }
}

/// A Windows toast through PowerShell's registered app id, so no setup is needed.
#[cfg(windows)]
const TOAST: &str = "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
$xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
$t = $xml.GetElementsByTagName('text'); \
$t.Item(0).AppendChild($xml.CreateTextNode($env:CLPP_NOTIFY_TITLE)) > $null; \
$t.Item(1).AppendChild($xml.CreateTextNode($env:CLPP_NOTIFY_MESSAGE)) > $null; \
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe').Show($toast)";

fn send(title: &str, message: &str) {
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", TOAST]);
        cmd.env("CLPP_NOTIFY_TITLE", title).env("CLPP_NOTIFY_MESSAGE", message);
        start(cmd);
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("osascript");
        cmd.args(["-e", "on run argv", "-e", "display notification (item 2 of argv) with title (item 1 of argv)", "-e", "end run", title, message]);
        start(cmd);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut cmd = std::process::Command::new("notify-send");
        cmd.args(["--", title, message]);
        start(cmd);
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (title, message);
    }
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn MessageBeep(kind: u32) -> i32;
}

/// A window with OK (or Yes and No when `question`); true when Yes was clicked.
fn dialog(title: &str, message: &str, question: bool) -> bool {
    #[cfg(windows)]
    {
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
        // MB_TOPMOST | MB_SETFOREGROUND, with an information or question icon.
        let kind = 0x0004_0000 | 0x0001_0000 | if question { 0x24 } else { 0x40 };
        let answer = unsafe { MessageBoxW(std::ptr::null_mut(), wide(message).as_ptr(), wide(title).as_ptr(), kind) };
        answer == 6 // IDYES
    }
    #[cfg(target_os = "macos")]
    {
        let script = if question {
            "on run argv\nset r to display dialog (item 2 of argv) with title (item 1 of argv) buttons {\"No\", \"Yes\"} default button \"Yes\"\nreturn button returned of r\nend run"
        } else {
            "on run argv\ndisplay dialog (item 2 of argv) with title (item 1 of argv) buttons {\"OK\"} default button \"OK\"\nend run"
        };
        let out = std::process::Command::new("osascript").args(["-e", script, title, message]).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).trim() == "Yes").unwrap_or(false)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let kind = if question { "--question" } else { "--info" };
        let status = std::process::Command::new("zenity").args([kind, "--title", title, "--text", message]).status();
        match status {
            Ok(s) => s.success() && question,
            // Without zenity, the terminal is the dialog.
            Err(_) => {
                println!("{}: {}", title, message);
                false
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (title, message, question);
        false
    }
}

fn beep() {
    #[cfg(windows)]
    unsafe {
        MessageBeep(0);
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\x07");
        let _ = out.flush();
    }
}
