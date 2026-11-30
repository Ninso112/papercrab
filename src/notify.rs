//! Desktop notifications, for when a long scan or PDF is done while the window is in the
//! background: `notify-send` on Linux, Notification Center on macOS, a toast on Windows.
//! Failing to show one is no error worth telling anyone about.

use std::process::Command;

/// The command that shows a notification on this platform. Title and text go in as arguments
/// or environment variables, never into a script, so no character in them can break it.
fn command(title: &str, body: &str) -> Command {
    if cfg!(windows) {
        let mut cmd = crate::command("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", WINDOWS_TOAST])
            .env("PAPERCRAB_TITLE", title)
            .env("PAPERCRAB_BODY", body);
        cmd
    } else if cfg!(target_os = "macos") {
        let mut cmd = crate::command("osascript");
        cmd.args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
            "-e",
            "end run",
            title,
            body,
        ]);
        cmd
    } else {
        let mut cmd = crate::command("notify-send");
        cmd.args([
            "--app-name=Papercrab",
            "--icon=papercrab",
            "--",
            title,
            body,
        ]);
        cmd
    }
}

/// A toast through PowerShell's registered app id, which Windows shows without an installer
/// entry of its own.
const WINDOWS_TOAST: &str = r#"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null
$xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$text = $xml.GetElementsByTagName('text')
$text.Item(0).AppendChild($xml.CreateTextNode($env:PAPERCRAB_TITLE)) > $null
$text.Item(1).AppendChild($xml.CreateTextNode($env:PAPERCRAB_BODY)) > $null
$id = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show([Windows.UI.Notifications.ToastNotification]::new($xml))
"#;

/// Shows a notification and returns at once.
pub fn show(title: &str, body: &str) {
    let _ = command(title, body)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_and_text_stay_arguments() {
        let title = "Scan done";
        let body = "3 pages; \"quotes\" and $(no shell) stay text";
        let cmd = command(title, body);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        if cfg!(windows) {
            let env: Vec<_> = cmd.get_envs().collect();
            assert!(env
                .iter()
                .any(|(k, v)| *k == "PAPERCRAB_BODY" && v.is_some_and(|v| v == body)));
        } else {
            assert_eq!(args[args.len() - 2..], [title, body]);
        }
        if cfg!(target_os = "linux") {
            assert_eq!(cmd.get_program(), "notify-send");
            assert!(
                args.contains(&"--".to_string()),
                "a title can't be read as an option"
            );
        }
    }
}
