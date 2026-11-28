//! Native WebView runner for Poly applications
//! Similar to Tauri/Electron but lightweight

#[cfg(feature = "native")]
use wry::WebViewBuilder;

use crate::config::PolyConfig;
#[cfg(feature = "native")]
use std::sync::Mutex;

/// Attach a WebView to a tao window.
///
/// On GTK (X11/Wayland) the WebView must be packed into the window's default
/// GTK box via `build_gtk` instead of `build(&window)`. wry's `build` path wraps
/// the X11 window in a second GTK toplevel whose child never receives a paint,
/// so the window draws as a blank GTK background with no page content. Packing
/// into the window's own box lets GTK size and paint the WebView.
///
/// Gated on `unix` without macOS: those are the GTK platforms. Windows has no
/// GTK, so it must keep using `build` below rather than referencing
/// `tao::platform::unix`.
#[cfg(all(feature = "native", unix, not(target_os = "macos")))]
fn attach_webview(
    builder: wry::WebViewBuilder<'_>,
    window: &tao::window::Window,
) -> Result<wry::WebView, wry::Error> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;

    let vbox = window
        .default_vbox()
        .expect("tao window should provide a default GTK box on Unix");
    builder.build_gtk(vbox)
}

#[cfg(all(feature = "native", not(all(unix, not(target_os = "macos")))))]
fn attach_webview(
    builder: wry::WebViewBuilder<'_>,
    window: &tao::window::Window,
) -> Result<wry::WebView, wry::Error> {
    builder.build(window)
}

#[cfg(feature = "native")]
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

/// Global window size tracking (for main window)
#[cfg(feature = "native")]
pub static MAIN_WINDOW_WIDTH: AtomicU32 = AtomicU32::new(1024);
#[cfg(feature = "native")]
pub static MAIN_WINDOW_HEIGHT: AtomicU32 = AtomicU32::new(768);
#[cfg(feature = "native")]
static NATIVE_HOST_HWND: AtomicIsize = AtomicIsize::new(0);
#[cfg(feature = "native")]
static NATIVE_EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "native")]
static NATIVE_SHUTDOWN_HOOK: Mutex<Option<Box<dyn Fn() + Send + Sync>>> = Mutex::new(None);

#[cfg(feature = "native")]
fn run_native_shutdown_hook() {
    let hook = NATIVE_SHUTDOWN_HOOK.lock().ok().and_then(|mut current| current.take());
    if let Some(hook) = hook {
        hook();
    }
}

/// Register application-owned cleanup to run as the native event loop exits.
#[cfg(feature = "native")]
pub fn register_shutdown_hook(hook: impl Fn() + Send + Sync + 'static) {
    if let Ok(mut current) = NATIVE_SHUTDOWN_HOOK.lock() { *current = Some(Box::new(hook)); }
}

/// Store the native shell window used as the parent for embedded Windows apps.
#[cfg(feature = "native")]
pub fn set_native_host_window(hwnd: isize) {
    NATIVE_HOST_HWND.store(hwnd, Ordering::Release);
}

/// Return the registered native shell HWND for app embedding.
#[cfg(feature = "native")]
pub fn native_host_window() -> Option<isize> {
    let hwnd = NATIVE_HOST_HWND.load(Ordering::Acquire);
    (hwnd != 0).then_some(hwnd)
}

/// Get main window size
#[cfg(feature = "native")]
pub fn get_main_window_size() -> (u32, u32) {
    (MAIN_WINDOW_WIDTH.load(Ordering::Relaxed), MAIN_WINDOW_HEIGHT.load(Ordering::Relaxed))
}

/// Configuration for native window
#[derive(Debug, Clone)]
pub struct NativeConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    pub fullscreen: bool,
    pub transparent: bool,
    pub decorations: bool,
    pub always_on_top: bool,
    pub dev_tools: bool,
    pub icon_path: Option<String>,
    pub tray_enabled: bool,
    pub tray_icon_path: Option<String>,
    pub tray_tooltip: Option<String>,
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
    pub tray_menu_items: Vec<(String, String)>,
    pub single_instance: bool,
    pub polyview_enabled: bool,
    pub background_color: (u8, u8, u8, u8),
}

impl Default for NativeConfig {
    fn default() -> Self {
        Self {
            title: "Poly App".to_string(),
            width: 1024,
            height: 768,
            resizable: true,
            fullscreen: false,
            transparent: false,
            decorations: true,
            always_on_top: false,
            dev_tools: false,
            icon_path: None,
            tray_enabled: false,
            tray_icon_path: None,
            tray_tooltip: None,
            minimize_to_tray: false,
            close_to_tray: false,
            tray_menu_items: Vec::new(),
            single_instance: false,
            polyview_enabled: true,
            background_color: (26, 26, 26, 255),
        }
    }
}

impl NativeConfig {
    pub fn new(title: &str) -> Self {
        Self { title: title.to_string(), ..Default::default() }
    }

    /// Create NativeConfig from PolyConfig (poly.toml)
    pub fn from_poly_config(config: &PolyConfig) -> Self {
        // Use window.icon_path first, fallback to build.icon_path
        let icon_path = config.window.icon_path.clone()
            .or_else(|| config.build.icon_path.clone());

        Self {
            title: config.get_title().to_string(),
            width: config.window.width,
            height: config.window.height,
            resizable: config.window.resizable,
            fullscreen: config.window.fullscreen,
            transparent: config.window.transparent,
            decorations: config.window.decorations,
            always_on_top: config.window.always_on_top,
            dev_tools: config.dev.devtools,
            icon_path,
            tray_enabled: config.tray.enabled,
            tray_icon_path: config.tray.icon_path.clone(),
            tray_tooltip: Some(config.get_tray_tooltip().to_string()),
            minimize_to_tray: config.tray.minimize_to_tray,
            close_to_tray: config.tray.close_to_tray,
            tray_menu_items: Vec::new(),
            single_instance: false,
            polyview_enabled: true,
            background_color: config.get_background_rgba(),
        }
    }

    pub fn with_size(mut self, width: u32, height: u32) -> Self {
        self.width = width; self.height = height; self
    }

    pub fn with_dev_tools(mut self, enabled: bool) -> Self {
        self.dev_tools = enabled; self
    }

    pub fn with_icon(mut self, path: &str) -> Self {
        self.icon_path = Some(path.to_string()); self
    }

    pub fn with_tray(mut self, enabled: bool) -> Self {
        self.tray_enabled = enabled; self
    }

    pub fn with_tray_icon(mut self, path: &str) -> Self {
        self.tray_icon_path = Some(path.to_string()); self
    }

    pub fn with_minimize_to_tray(mut self, enabled: bool) -> Self {
        self.minimize_to_tray = enabled; self
    }

    pub fn with_close_to_tray(mut self, enabled: bool) -> Self {
        self.close_to_tray = enabled; self
    }

    pub fn with_decorations(mut self, enabled: bool) -> Self {
        self.decorations = enabled; self
    }

    pub fn with_transparent(mut self, enabled: bool) -> Self {
        self.transparent = enabled; self
    }

    pub fn with_single_instance(mut self, enabled: bool) -> Self {
        self.single_instance = enabled; self
    }

    pub fn with_polyview(mut self, enabled: bool) -> Self {
        self.polyview_enabled = enabled; self
    }

    pub fn with_background_color(mut self, r: u8, g: u8, b: u8, a: u8) -> Self {
        self.background_color = (r, g, b, a); self
    }
}

// ============================================
// Native Dialogs API
// ============================================

#[cfg(feature = "native")]
pub fn dialog_open_file(title: Option<&str>, filters: Option<Vec<(&str, &[&str])>>) -> Option<String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(t) = title { dialog = dialog.set_title(t); }
    if let Some(f) = filters { for (name, exts) in f { dialog = dialog.add_filter(name, exts); } }
    dialog.pick_file().map(|p| p.to_string_lossy().to_string())
}

#[cfg(feature = "native")]
pub fn dialog_open_files(title: Option<&str>, filters: Option<Vec<(&str, &[&str])>>) -> Vec<String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(t) = title { dialog = dialog.set_title(t); }
    if let Some(f) = filters { for (name, exts) in f { dialog = dialog.add_filter(name, exts); } }
    dialog.pick_files().map(|f| f.into_iter().map(|p| p.to_string_lossy().to_string()).collect()).unwrap_or_default()
}

#[cfg(feature = "native")]
pub fn dialog_save_file(title: Option<&str>, default_name: Option<&str>, filters: Option<Vec<(&str, &[&str])>>) -> Option<String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(t) = title { dialog = dialog.set_title(t); }
    if let Some(name) = default_name { dialog = dialog.set_file_name(name); }
    if let Some(f) = filters { for (name, exts) in f { dialog = dialog.add_filter(name, exts); } }
    dialog.save_file().map(|p| p.to_string_lossy().to_string())
}

#[cfg(feature = "native")]
pub fn dialog_pick_folder(title: Option<&str>) -> Option<String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(t) = title { dialog = dialog.set_title(t); }
    dialog.pick_folder().map(|p| p.to_string_lossy().to_string())
}

#[derive(Debug, Clone, Copy)]
pub enum MessageLevel { Info, Warning, Error }

#[cfg(feature = "native")]
pub fn dialog_message(title: &str, message: &str, level: MessageLevel) {
    let lvl = match level {
        MessageLevel::Info => rfd::MessageLevel::Info,
        MessageLevel::Warning => rfd::MessageLevel::Warning,
        MessageLevel::Error => rfd::MessageLevel::Error,
    };
    rfd::MessageDialog::new().set_title(title).set_description(message).set_level(lvl).show();
}

#[cfg(feature = "native")]
pub fn dialog_confirm(title: &str, message: &str) -> bool {
    rfd::MessageDialog::new()
        .set_title(title).set_description(message)
        .set_level(rfd::MessageLevel::Info)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show() == rfd::MessageDialogResult::Yes
}

#[cfg(not(feature = "native"))]
pub fn dialog_open_file(_: Option<&str>, _: Option<Vec<(&str, &[&str])>>) -> Option<String> { None }
#[cfg(not(feature = "native"))]
pub fn dialog_open_files(_: Option<&str>, _: Option<Vec<(&str, &[&str])>>) -> Vec<String> { vec![] }
#[cfg(not(feature = "native"))]
pub fn dialog_save_file(_: Option<&str>, _: Option<&str>, _: Option<Vec<(&str, &[&str])>>) -> Option<String> { None }
#[cfg(not(feature = "native"))]
pub fn dialog_pick_folder(_: Option<&str>) -> Option<String> { None }
#[cfg(not(feature = "native"))]
pub fn dialog_message(_: &str, _: &str, _: MessageLevel) {}
#[cfg(not(feature = "native"))]
pub fn dialog_confirm(_: &str, _: &str) -> bool { false }


// ============================================
// Window Management
// ============================================

#[cfg(feature = "native")]
pub(crate) fn load_icon_image(path: &str) -> Result<image::DynamicImage, Box<dyn std::error::Error>> {
    Ok(image::ImageReader::open(path)?.decode()?)
}

#[cfg(feature = "native")]
pub(crate) fn load_window_icon(path: &str) -> Result<tao::window::Icon, Box<dyn std::error::Error>> {

    #[cfg(target_os = "windows")]
    if std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ico"))
    {
        use tao::platform::windows::IconExtWindows;
        return Ok(tao::window::Icon::from_path(path, None)?);
    }

    let img = load_icon_image(path)?.to_rgba8();
    let (width, height) = img.dimensions();
    Ok(tao::window::Icon::from_rgba(img.into_raw(), width, height)?)
}

#[cfg(all(feature = "native", target_os = "windows"))]
fn register_native_host_window(window: &tao::window::Window) -> Result<(), Box<dyn std::error::Error>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle()?.as_raw();
    let RawWindowHandle::Win32(handle) = handle else {
        return Err("The native shell did not provide a Win32 window handle.".into());
    };
    set_native_host_window(handle.hwnd.get());
    Ok(())
}

/// Run a native window with HTML content
#[cfg(feature = "native")]
pub fn run_native_window(html: &str, config: NativeConfig) -> Result<(), Box<dyn std::error::Error>> {
    use tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };

    let event_loop = EventLoop::new();

    let mut builder = WindowBuilder::new()
        .with_title(&config.title)
        .with_inner_size(tao::dpi::LogicalSize::new(config.width, config.height))
        .with_resizable(config.resizable)
        .with_decorations(config.decorations)
        .with_always_on_top(config.always_on_top)
        .with_transparent(config.transparent);

    if let Some(ref icon_path) = config.icon_path {
        match load_window_icon(icon_path) {
            Ok(icon) => builder = builder.with_window_icon(Some(icon)),
            Err(error) => eprintln!("[Poly] Could not load window icon '{}': {error}", icon_path),
        }
    }

    let window = builder.build(&event_loop)?;
    #[cfg(target_os = "windows")]
    register_native_host_window(&window)?;

    // Set background color to prevent flickering/shadow pulsing
    let bg_color = if config.transparent {
        (0, 0, 0, 0)
    } else {
        config.background_color
    };

    let webview = attach_webview(
        WebViewBuilder::new()
            .with_html(html)
            .with_devtools(config.dev_tools)
            .with_transparent(config.transparent)
            .with_background_color(bg_color),
        &window,
    )?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::Resized(size), .. } => {
                let _ = webview.set_bounds(wry::Rect {
                    position: wry::dpi::Position::Logical(wry::dpi::LogicalPosition::new(0.0, 0.0)),
                    size: wry::dpi::Size::Physical(wry::dpi::PhysicalSize::new(size.width, size.height)),
                });
            }
            _ => {}
        }
    });
}

/// Run a native window with a URL
#[cfg(feature = "native")]
pub fn run_native_url(url: &str, config: NativeConfig) -> Result<(), Box<dyn std::error::Error>> {
    use tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };
    use tao::platform::run_return::EventLoopExtRunReturn;
    use std::sync::{Arc, Mutex};
    use std::rc::Rc;

    let mut event_loop = EventLoop::new();
    NATIVE_EXIT_REQUESTED.store(false, Ordering::Release);

    let mut builder = WindowBuilder::new()
        .with_title(&config.title)
        .with_inner_size(tao::dpi::LogicalSize::new(config.width as f64, config.height as f64))
        .with_resizable(config.resizable)
        .with_decorations(config.decorations)
        .with_transparent(config.transparent);

    if let Some(ref icon_path) = config.icon_path {
        match load_window_icon(icon_path) {
            Ok(icon) => builder = builder.with_window_icon(Some(icon)),
            Err(error) => eprintln!("[Poly] Could not load window icon '{}': {error}", icon_path),
        }
    }

    let window = builder.build(&event_loop)?;
    #[cfg(target_os = "windows")]
    register_native_host_window(&window)?;
    let window = Arc::new(window);
    let window_clone = Arc::clone(&window);

    // Initialize window size tracking
    MAIN_WINDOW_WIDTH.store(config.width, Ordering::Relaxed);
    MAIN_WINDOW_HEIGHT.store(config.height, Ordering::Relaxed);

    // Create system tray if enabled
    let _tray = if config.tray_enabled {
        use crate::tray::{TrayConfig, TrayMenuItem, create_tray};

        // Build menu items from config
        let mut menu_items = Vec::new();
        for (id, label) in &config.tray_menu_items {
            if id == "separator" {
                menu_items.push(TrayMenuItem::Separator);
            } else {
                menu_items.push(TrayMenuItem::Item {
                    id: id.clone(),
                    label: label.clone(),
                    enabled: true,
                });
            }
        }

        // Add default items if none specified
        if menu_items.is_empty() {
            menu_items = vec![
                TrayMenuItem::Item { id: "show".to_string(), label: "Show".to_string(), enabled: true },
                TrayMenuItem::Separator,
                TrayMenuItem::Item { id: "quit".to_string(), label: "Quit".to_string(), enabled: true },
            ];
        }

        let mut tray_config = TrayConfig::new(&config.tray_tooltip.clone().unwrap_or_else(|| config.title.clone()))
            .with_menu(menu_items);

        if let Some(ref icon_path) = config.tray_icon_path {
            tray_config = tray_config.with_icon(icon_path);
        } else if let Some(ref icon_path) = config.icon_path {
            tray_config = tray_config.with_icon(icon_path);
        }

        match create_tray(tray_config) {
            Ok(handle) => Some(handle),
            Err(e) => {
                eprintln!("Warning: Failed to create system tray: {}", e);
                None
            }
        }
    } else {
        None
    };

    // Store tray handle and config for event handling
    let tray_handle = Rc::new(Mutex::new(_tray));
    let close_to_tray = config.close_to_tray;
    let minimize_to_tray = config.minimize_to_tray;
    let tray_enabled = config.tray_enabled;

    // Set background color to prevent flickering/shadow pulsing
    let bg_color = if config.transparent {
        (0, 0, 0, 0)
    } else {
        config.background_color
    };

    // Prepare the titlebar startup script that runs on every page
    let titlebar_config = crate::titlebar::get_titlebar();

    // Keep PolyView available to regular Poly apps. NCOS opts out because its
    // app and browser surfaces are hosted by the native window manager.
    let polyview_js = if config.polyview_enabled { crate::polyview::get_polyview_element_js() } else { String::new() };

    // Get OS theme initialization JavaScript
    let theme_js = crate::theme::get_theme_init_script();

    let init_script = if titlebar_config.enabled {
        let html_escaped = titlebar_config.html.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${");
        let css_escaped = titlebar_config.css.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${");
        let js_escaped = titlebar_config.js.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${");

        format!(r#"
// PolyView compatibility helper
{polyview}

// OS Theme CSS Variables
{theme}

(function() {{
    function mountTitlebar() {{
        if (document.getElementById('poly-titlebar')) return;

        const titlebar = document.createElement('div');
        titlebar.id = 'poly-titlebar';
        titlebar.innerHTML = `{html}`;

        const style = document.createElement('style');
        style.id = 'poly-titlebar-style';
        style.textContent = `{css}`;

        if (document.head) document.head.appendChild(style);
        if (document.body) document.body.insertBefore(titlebar, document.body.firstChild);

        {js}
    }}

    // Mount immediately when the DOM is ready
    if (document.readyState === 'loading') {{
        document.addEventListener('DOMContentLoaded', mountTitlebar);
    }} else {{
        mountTitlebar();
    }}

    // Restore the titlebar if page scripts remove it
    const observer = new MutationObserver(() => {{
        if (!document.getElementById('poly-titlebar') && document.body) {{
            mountTitlebar();
        }}
    }});

    if (document.body) {{
        observer.observe(document.body, {{ childList: true, subtree: false }});
    }} else {{
        document.addEventListener('DOMContentLoaded', () => {{
            observer.observe(document.body, {{ childList: true, subtree: false }});
        }});
    }}
}})();
"#,
            theme = theme_js,
            polyview = polyview_js,
            html = html_escaped,
            css = css_escaped,
            js = js_escaped,
        )
    } else {
        format!("{}\n{}", polyview_js, theme_js)
    };

    let webview_builder = wry::WebViewBuilder::new()
        .with_url(url)
        .with_devtools(config.dev_tools)
        .with_transparent(config.transparent)
        .with_background_color(bg_color)
        .with_initialization_script(&init_script)
        .with_initialization_script(crate::webview_native::FULLSCREEN_SHORTCUT_SCRIPT)
        .with_ipc_handler(move |msg: wry::http::Request<String>| {
            let body = msg.body();
            match body.as_str() {
                "poly:ncos:toggle-fullscreen" => crate::webview_native::request_fullscreen_toggle(),
                "minimize" => {
                    if minimize_to_tray && tray_enabled {
                        window_clone.set_visible(false);
                    } else {
                        window_clone.set_minimized(true);
                    }
                }
                "maximize" => {
                    window_clone.set_maximized(!window_clone.is_maximized());
                }
                "restore" => {
                    window_clone.set_visible(true);
                    window_clone.set_minimized(false);
                    window_clone.set_maximized(false);
                    window_clone.set_focus();
                }
                "close" => {
                    if close_to_tray && tray_enabled {
                        window_clone.set_visible(false);
                    } else {
                        NATIVE_EXIT_REQUESTED.store(true, Ordering::Release);
                    }
                }
                "drag" => {
                    let _ = window_clone.drag_window();
                }
                "hide" => {
                    window_clone.set_visible(false);
                }
                "show" => {
                    window_clone.set_visible(true);
                    window_clone.set_focus();
                }
                _ => {}
            }
        });
    let webview = attach_webview(webview_builder, &window)?;

    let window_for_tray = Arc::clone(&window);

    // WebView manager for multi-webview support
    let mut webview_manager = crate::webview_native::WebViewManager::new();
    webview_manager.set_main_webview(webview);
    let mut restore_maximized_after_fullscreen = false;

    // `run()` exits the whole process on Windows. Returning here is required
    // so callers such as `poly dev --native` can clean up their child servers.
    event_loop.run_return(move |event, _, control_flow| {
        let cadence_ms = if crate::webview_native::native_surface_interaction_active() { 8 } else { 50 };
        *control_flow = ControlFlow::WaitUntil(
            std::time::Instant::now() + std::time::Duration::from_millis(cadence_ms),
        );

        // Process pending WebView operations
        webview_manager.process_pending_operations(&window);

        // Handle tray events
        if let Some(ref tray) = *tray_handle.lock().unwrap() {
            while let Some(tray_event) = tray.poll_event() {
                match tray_event {
                    crate::tray::TrayEvent::MenuClick { id } => {
                        match id.as_str() {
                            "show" => {
                                window_for_tray.set_visible(true);
                                window_for_tray.set_focus();
                            }
                            "quit" | "exit" => {
                                window_for_tray.set_visible(false);
                                webview_manager.shutdown();
                                run_native_shutdown_hook();
                                *control_flow = ControlFlow::Exit;
                            }
                            _ => {
                                // Send custom menu event to webview
                                let js = format!("window.dispatchEvent(new CustomEvent('polytray', {{ detail: {{ id: '{}' }} }}));", id);
                                if let Some(wv) = webview_manager.main_webview() {
                                    let _ = wv.evaluate_script(&js);
                                }
                            }
                        }
                    }
                    crate::tray::TrayEvent::IconClick | crate::tray::TrayEvent::IconDoubleClick => {
                        window_for_tray.set_visible(true);
                        window_for_tray.set_focus();
                    }
                }
            }
        }

        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if close_to_tray && tray_enabled {
                    window_for_tray.set_visible(false);
                } else {
                    window_for_tray.set_visible(false);
                    webview_manager.shutdown();
                    run_native_shutdown_hook();
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent { event: WindowEvent::Resized(size), .. } => {
                // Update global window size tracking
                MAIN_WINDOW_WIDTH.store(size.width, Ordering::Relaxed);
                MAIN_WINDOW_HEIGHT.store(size.height, Ordering::Relaxed);
                webview_manager.resize_main_to_window(&window_for_tray);
            }
            Event::WindowEvent { event: WindowEvent::ScaleFactorChanged { .. }, .. } => {
                webview_manager.resize_main_to_window(&window_for_tray);
            }
            Event::MainEventsCleared => {
                if NATIVE_EXIT_REQUESTED.swap(false, Ordering::AcqRel) {
                    window_for_tray.set_visible(false);
                    webview_manager.shutdown();
                    run_native_shutdown_hook();
                    *control_flow = ControlFlow::Exit;
                }
                if crate::webview_native::take_fullscreen_toggle_request() {
                    if window_for_tray.fullscreen().is_none() {
                        // Tao's Windows non-client calculation uses rcWork for maximized
                        // windows, even after fullscreen is requested. Temporarily clear
                        // maximized state so the fullscreen client area covers the monitor.
                        restore_maximized_after_fullscreen = window_for_tray.is_maximized();
                        if restore_maximized_after_fullscreen {
                            window_for_tray.set_maximized(false);
                        }
                        window_for_tray.set_fullscreen(Some(tao::window::Fullscreen::Borderless(None)));
                    } else {
                        window_for_tray.set_fullscreen(None);
                        if restore_maximized_after_fullscreen {
                            window_for_tray.set_maximized(true);
                        }
                        restore_maximized_after_fullscreen = false;
                    }
                }
            }
            Event::LoopDestroyed => {
                // Tear down child apps before CEF and keep this on the native
                // application thread, as required by CEF's lifecycle contract.
                webview_manager.shutdown();
                run_native_shutdown_hook();
                crate::cef_osr::shutdown();
            }
            _ => {}
        }
    });

    Ok(())
}

// ============================================
// Tray Icon Helpers
// ============================================

#[cfg(feature = "native")]
#[allow(dead_code)]
fn create_default_tray_icon() -> Result<tray_icon::Icon, Box<dyn std::error::Error>> {
    let size = 32u32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let dist = ((x as f32 - 16.0).powi(2) + (y as f32 - 16.0).powi(2)).sqrt();
            if dist < 14.0 {
                rgba.extend_from_slice(&[93, 193, 210, 255]); // Poly cyan
            } else if dist < 16.0 {
                rgba.extend_from_slice(&[93, 193, 210, ((16.0 - dist) * 127.0) as u8]);
            } else {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    Ok(tray_icon::Icon::from_rgba(rgba, size, size)?)
}

// ============================================
// Stubs
// ============================================

#[cfg(not(feature = "native"))]
pub fn run_native_window(_: &str, _: NativeConfig) -> Result<(), Box<dyn std::error::Error>> {
    Err("Native feature not enabled".into())
}

#[cfg(not(feature = "native"))]
pub fn run_native_url(_: &str, _: NativeConfig) -> Result<(), Box<dyn std::error::Error>> {
    Err("Native feature not enabled".into())
}

pub fn generate_native_bundle(
    project_path: &std::path::Path,
    html_content: &str,
    config: &NativeConfig,
    release: bool,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let dist = project_path.join(if release { "dist/release" } else { "dist/debug" });
    std::fs::create_dir_all(&dist)?;
    std::fs::write(dist.join("index.html"), html_content)?;
    std::fs::write(dist.join("poly.json"), serde_json::to_string_pretty(&serde_json::json!({
        "title": config.title, "width": config.width, "height": config.height,
        "resizable": config.resizable, "devTools": config.dev_tools,
    }))?)?;
    Ok(dist)
}
