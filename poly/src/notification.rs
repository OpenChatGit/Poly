//! Native Notifications API for Poly
//! Send OS notifications from JavaScript

/// Identify Poly to macOS's notification centre before the first notification
/// is delivered.
///
/// `mac-notification-sys` presents notifications as whichever bundle it is told
/// to impersonate. Left unset it falls back to `com.apple.Terminal`, which is
/// why macOS asks which program should handle the notification instead of
/// showing a normal toast. The identity is therefore read from the running
/// `.app`'s `Info.plist`, which is the same identifier Poly writes at build
/// time.
///
/// A bare binary (`poly run --native` from a terminal) is not a bundle, so it
/// has no identifier LaunchServices can resolve and notifications keep the
/// library's fallback. That case is reported once instead of silently
/// impersonating Terminal.
#[cfg(all(feature = "native", target_os = "macos"))]
fn ensure_notification_identity() {
    use once_cell::sync::Lazy;

    // `set_application` succeeds only once per process and every later call
    // returns an error, so resolve the identity exactly once.
    static IDENTITY: Lazy<Option<String>> = Lazy::new(|| {
        let identifier = bundle_identifier()?;
        match notify_rust::set_application(&identifier) {
            Ok(()) => Some(identifier),
            Err(error) => {
                eprintln!(
                    "warning: could not register the app as a notification sender ({identifier}): {error}"
                );
                None
            }
        }
    });

    if IDENTITY.is_none() {
        eprintln!(
            "warning: this process is not a macOS app bundle, so it cannot post notifications \
             as itself. Run the packaged .app to receive alerts."
        );
    }
}

/// Open the OS notification settings for this app.
///
/// Notification permission is granted outside the app, and the notification
/// client reports neither denial nor impersonation as an error, so a user
/// cannot tell from a successful call whether an alert was actually shown.
/// Offering a way to reach the settings pane is the only reliable remedy.
pub fn open_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        // Ventura and later use the Notifications extension pane; the `id`
        // parameter selects this app when the system recognises its bundle.
        // Monterey and earlier use the older preference pane.
        let urls: Vec<String> = match bundle_identifier() {
            Some(identifier) => vec![
                format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={identifier}"),
                "x-apple.systempreferences:com.apple.Notifications-Settings.extension".to_string(),
                "x-apple.systempreferences:com.apple.preference.notifications".to_string(),
            ],
            None => vec![
                "x-apple.systempreferences:com.apple.Notifications-Settings.extension".to_string(),
                "x-apple.systempreferences:com.apple.preference.notifications".to_string(),
            ],
        };

        let mut last_error = None;
        for url in urls {
            match std::process::Command::new("open").arg(&url).status() {
                Ok(status) if status.success() => return Ok(()),
                Ok(status) => last_error = Some(format!("`open` exited with {status}")),
                Err(error) => last_error = Some(error.to_string()),
            }
        }
        Err(format!(
            "Could not open macOS notification settings: {}",
            last_error.unwrap_or_else(|| "no settings URL was accepted".to_string())
        ))
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:notifications"])
            .status()
            .map(|_| ())
            .map_err(|error| format!("Could not open Windows notification settings: {error}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Err(
            "Linux delivers notifications through the desktop environment's notification \
             daemon, which has no per-app permission screen to open. Delivery failures are \
             reported by the daemon itself."
                .to_string(),
        )
    }
}


/// `CFBundleIdentifier` of the `.app` bundle containing this executable.
#[cfg(all(feature = "native", target_os = "macos"))]
fn bundle_identifier() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    // `Contents/MacOS/<exe>` -> `Contents` -> `<App>.app`
    let contents = exe.parent()?;
    if contents.file_name()? != "MacOS" {
        return None;
    }
    let app = contents.parent()?;
    if app.extension()? != "app" {
        return None;
    }
    let plist = std::fs::read_to_string(contents.join("Info.plist")).ok()?;
    parse_plist_string(&plist, "CFBundleIdentifier")
}

/// Minimal `Info.plist` reader for a single top-level string value.
///
/// Avoids a plist dependency for one key: the file Poly writes is a flat
/// XML dictionary, so the value always follows its `<key>` element.
#[cfg(all(feature = "native", target_os = "macos"))]
fn parse_plist_string(plist: &str, key: &str) -> Option<String> {
    let key_tag = format!("<key>{key}</key>");
    let rest = plist.split_once(&key_tag)?.1;
    let value_start = rest.find("<string>")? + "<string>".len();
    let value_end = rest[value_start..].find("</string>")? + value_start;
    let value = rest[value_start..value_end].trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Show a native notification
#[cfg(feature = "native")]
pub fn show(title: &str, body: &str, icon: Option<&str>) -> Result<(), String> {
    use notify_rust::Notification;

    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(reason) = session_bus_unavailable_reason() {
        return Err(reason);
    }

    #[cfg(target_os = "macos")]
    ensure_notification_identity();

    let mut notification = Notification::new();
    notification.summary(title);
    notification.body(body);
    
    // Set app name
    notification.appname("Poly");
    
    // Set icon if provided (path to image)
    if let Some(icon_path) = icon {
        notification.icon(icon_path);
    }
    
    notification.show()
        .map_err(|e| format!("Notification error: {}", e))?;
    
    Ok(())
}

/// Show notification with timeout (in milliseconds)
#[cfg(feature = "native")]
pub fn show_with_timeout(title: &str, body: &str, timeout_ms: u32) -> Result<(), String> {
    use notify_rust::Notification;
    use notify_rust::Timeout;

    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(reason) = session_bus_unavailable_reason() {
        return Err(reason);
    }

    #[cfg(target_os = "macos")]
    ensure_notification_identity();
    
    Notification::new()
        .summary(title)
        .body(body)
        .appname("Poly")
        .timeout(Timeout::Milliseconds(timeout_ms))
        .show()
        .map_err(|e| format!("Notification error: {}", e))?;
    
    Ok(())
}

/// Explain why notifications cannot be delivered on this Linux host.
///
/// Desktop notifications go through the user's D-Bus session and a notification
/// daemon. Headless containers, CI runners, and plain SSH sessions have neither,
/// while the underlying client only reports a missing socket path. Return `None`
/// when a session bus looks reachable so a real delivery failure is still
/// reported by the notification client itself.
#[cfg(all(unix, not(target_os = "macos")))]
fn session_bus_unavailable_reason() -> Option<String> {
    // An explicit address is authoritative; let the client try and report.
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
        return None;
    }

    let socket = session_bus_socket();
    if socket.as_deref().is_some_and(std::path::Path::exists) {
        return None;
    }

    Some(explanation_for_missing_bus(socket.as_deref()))
}

/// Conventional location of the user's D-Bus session socket when
/// `DBUS_SESSION_BUS_ADDRESS` is not set.
#[cfg(all(unix, not(target_os = "macos")))]
fn session_bus_socket() -> Option<std::path::PathBuf> {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        return Some(std::path::PathBuf::from(runtime_dir).join("bus"));
    }
    // SAFETY: `getuid` has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    Some(std::path::PathBuf::from(format!("/run/user/{uid}/bus")))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn explanation_for_missing_bus(socket: Option<&std::path::Path>) -> String {
    let location = socket
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "the user D-Bus session".to_string());
    format!(
        "Notifications need a D-Bus session bus and a notification daemon, and none is reachable at \
         {location}. This is expected in headless containers, CI runners, and plain SSH sessions. Run \
         the app inside a graphical desktop session, or share the host's session bus with the container \
         (for example mount /run/user/<uid>/bus and set DBUS_SESSION_BUS_ADDRESS) if notifications must \
         work there."
    )
}

// Stubs for non-native
#[cfg(not(feature = "native"))]
pub fn show(_title: &str, _body: &str, _icon: Option<&str>) -> Result<(), String> {
    Err("Requires native feature".to_string())
}

#[cfg(not(feature = "native"))]
pub fn show_with_timeout(_title: &str, _body: &str, _timeout_ms: u32) -> Result<(), String> {
    Err("Requires native feature".to_string())
}

#[cfg(all(test, feature = "native", unix, not(target_os = "macos")))]
mod linux_tests {
    use super::explanation_for_missing_bus;

    #[test]
    fn missing_bus_message_names_the_socket_and_the_fix() {
        let message = explanation_for_missing_bus(Some(std::path::Path::new("/run/user/1000/bus")));

        assert!(message.contains("/run/user/1000/bus"));
        assert!(message.contains("D-Bus"));
        assert!(message.contains("headless containers"));
    }
}

#[cfg(all(test, feature = "native", target_os = "macos"))]
mod macos_tests {
    use super::parse_plist_string;

    #[test]
    fn reads_the_bundle_identifier_from_an_info_plist() {
        let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>Poly Sample</string>
    <key>CFBundleIdentifier</key>
    <string>com.poly.poly-sample</string>
</dict>
</plist>"#;

        assert_eq!(
            parse_plist_string(plist, "CFBundleIdentifier"),
            Some("com.poly.poly-sample".to_string())
        );
    }

    #[test]
    fn returns_none_when_the_key_is_absent() {
        let plist = "<plist><dict><key>CFBundleName</key><string>App</string></dict></plist>";
        assert_eq!(parse_plist_string(plist, "CFBundleIdentifier"), None);
    }

    #[test]
    fn does_not_confuse_a_key_prefix_with_the_key() {
        // `CFBundleIdentifierX` must not satisfy a `CFBundleIdentifier` lookup.
        let plist = "<plist><dict><key>CFBundleIdentifierX</key><string>nope</string></dict></plist>";
        assert_eq!(parse_plist_string(plist, "CFBundleIdentifier"), None);
    }
}
