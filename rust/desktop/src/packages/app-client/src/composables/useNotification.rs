use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;
use crate::prelude::*;

fn first_text(values: &[&str]) -> String {
    notify_first_text(values)
}

pub fn should_notify_completion(window_focused: bool, enabled: bool) -> bool {
    enabled && !window_focused
}

pub fn notify_first_text(values: &[&str]) -> String {
    for value in values {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

pub fn completion_notification_copy(locale: Locale, session_title: &str) -> (String, String) {
    (
        t(locale, "settings.notifyTitle").to_string(),
        notify_first_text(&[session_title, t(locale, "settings.notifyFallback")]),
    )
}

pub fn question_notification_copy(
    locale: Locale,
    session_title: &str,
    question_preview: &str,
) -> (String, String) {
    (
        t(locale, "settings.notifyQuestionTitle").to_string(),
        notify_first_text(&[
            question_preview,
            session_title,
            t(locale, "settings.notifyQuestionFallback"),
        ]),
    )
}

pub fn approval_notification_copy(
    locale: Locale,
    session_title: &str,
    tool_name: &str,
) -> (String, String) {
    (
        t(locale, "settings.notifyApprovalTitle").to_string(),
        notify_first_text(&[
            tool_name,
            session_title,
            t(locale, "settings.notifyApprovalFallback"),
        ]),
    )
}

pub fn notify_toast(title: &str, text: &str) {
    let script_path = kimi_home().join("toast-notify.ps1");
    let body = "param([string]$Title, [string]$Message, [string]$Sound)
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime] | Out-Null
$template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$texts = $template.GetElementsByTagName('text')
$texts.Item(0).AppendChild($template.CreateTextNode($Title)) | Out-Null
$texts.Item(1).AppendChild($template.CreateTextNode($Message)) | Out-Null
$toast = [Windows.UI.Notifications.ToastNotification]::new($template)
$manager = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('1AC14E77-02E7-4E5D-B744-2EB1AE5198B7')
$manager.Show($toast)
if ($Sound -eq '1') { [System.Media.SystemSounds]::Exclamation.Play() }
";
    let needs_write = std::fs::read_to_string(&script_path)
        .map(|cur| cur != body)
        .unwrap_or(true);
    if needs_write {
        let _ = std::fs::write(&script_path, body);
    }
    let trimmed: String = text.chars().take(140).collect();
    let script_owned = script_path.to_string_lossy().to_string();
    let sound_on = read_local_json_for_init()
        .get("notifySound")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let title_owned = title.to_string();
    std::thread::spawn(move || {
        let mut cmd = Command::new("powershell");
        cmd.args([
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_owned,
            &title_owned,
            &trimmed,
            if sound_on { "1" } else { "0" },
        ]);
        let _ = run_command_capped(cmd, Duration::from_secs(10), 64 * 1024);
    });
}
