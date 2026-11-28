//! Native Notifications API for Poly
//! Send OS notifications from JavaScript

/// Show a native notification
#[cfg(feature = "native")]
pub fn show(title: &str, body: &str, icon: Option<&str>) -> Result<(), String> {
    use notify_rust::Notification;

    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(reason) = session_bus_unavailable_reason() {
        return Err(reason);
    }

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
mod tests {
    use super::explanation_for_missing_bus;

    #[test]
    fn missing_bus_message_names_the_socket_and_the_fix() {
        let message = explanation_for_missing_bus(Some(std::path::Path::new("/run/user/1000/bus")));

        assert!(message.contains("/run/user/1000/bus"));
        assert!(message.contains("D-Bus"));
        assert!(message.contains("headless containers"));
    }
}
