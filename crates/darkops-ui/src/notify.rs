use std::process::Command;
use std::thread;

/// Fire a non-blocking native OS desktop notification (Windows Toast / macOS / Linux).
pub fn send_native_notification(title: &str, body: &str) {
    let title = sanitize(title);
    let body = sanitize(body);

    let _ = thread::Builder::new()
        .name("darkops-notify".to_string())
        .spawn(move || {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;

                let ps_script = format!(
                    "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
                     $xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
                     $nodes = $xml.GetElementsByTagName('text'); \
                     $nodes.Item(0).AppendChild($xml.CreateTextNode('{title}')) | Out-Null; \
                     $nodes.Item(1).AppendChild($xml.CreateTextNode('{body}')) | Out-Null; \
                     $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
                     [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('DarkOps Studio').Show($toast)"
                );

                let _ = Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &ps_script])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
            }

            #[cfg(target_os = "macos")]
            {
                let script = format!("display notification \"{body}\" with title \"{title}\"");
                let _ = Command::new("osascript").args(["-e", &script]).output();
            }

            #[cfg(all(unix, not(target_os = "macos")))]
            {
                let _ = Command::new("notify-send").args([&title, &body]).output();
            }
        });
}

fn sanitize(s: &str) -> String {
    s.replace('\'', " ")
        .replace('"', " ")
        .replace(['\r', '\n'], " ")
        .chars()
        .take(180)
        .collect()
}
