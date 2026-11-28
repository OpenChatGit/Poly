use clap::{Parser, Subcommand};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;
use notify::{Watcher, RecursiveMode, Event, EventKind};

mod packages;
mod build;
#[cfg(feature = "experimental-virtual-drive")]
mod native_app;
mod polyview_proxy;
mod scaffold;
mod system_api;
mod user_data;
mod dev_server;
mod app_build;
use app_build::{build_app, extract_toml_value};
mod app_runtime;
use app_runtime::{open_url_window, run_app_result, run_browser_mode, run_native_app_impl as run_native_app};
use dev_server::{
    handle_ipc_invoke_system_only as invoke_ipc_system_only,
    handle_ipc_plugin_stream as invoke_ipc_plugin_stream,
    run_dev_server,
};
use system_api::handle_system_api;
use scaffold::{create_project, init_project, selected_project_template};
use polyview_proxy::{handle_polyview_proxy, handle_polyview_proxy_post};

// ANSI color codes for terminal output
const CYAN: &str = "\x1b[36m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const RED: &str = "\x1b[31m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(feature = "experimental-virtual-drive")]
const NCOS_VIRTUAL_DRIVE_API: &str = r#"ncos: {
  drive: {
    async list(path = 'C:/') { return poly.invoke('__poly_virtual_drive_list', { path }); },
    async readText(path) { return poly.invoke('__poly_virtual_drive_read_text', { path }); },
    async writeText(path, contents) { return poly.invoke('__poly_virtual_drive_write_text', { path, contents }); },
    async createDirectory(path) { return poly.invoke('__poly_virtual_drive_create_directory', { path }); },
    async delete(path) { return poly.invoke('__poly_virtual_drive_delete', { path }); },
    async prepareInstall(appId, versionId) { return poly.invoke('__poly_ncos_app_prepare_install', { appId, versionId }); },
    async verifyInstall(appId, versionId) { return poly.invoke('__poly_ncos_app_install_verify', { appId, versionId }); },
    forApp(appId) {
      const id = String(appId || '').trim().toLowerCase();
      if (!/^[a-z0-9][a-z0-9._-]{0,63}$/.test(id)) throw new TypeError('Invalid NCOS app id.');
      const base = `C:/System/Apps/${id}/Data`;
      const child = (path = '') => {
        const relative = String(path || '').replace(/\\/g, '/').replace(/^\/+/, '');
        if (relative.split('/').some(part => !part || part === '.' || part === '..' || part.includes(':'))) throw new TypeError('Invalid NCOS app data path.');
        return relative ? `${base}/${relative}` : base;
      };
      return Object.freeze({
        list(path = '') { return poly.ncos.drive.list(child(path)); },
        readText(path) { return poly.ncos.drive.readText(child(path)); },
        writeText(path, contents) { return poly.ncos.drive.writeText(child(path), contents); },
        createDirectory(path) { return poly.ncos.drive.createDirectory(child(path)); },
        delete(path) { return poly.ncos.drive.delete(child(path)); }
      });
    }
  }
},"#;

#[cfg(not(feature = "experimental-virtual-drive"))]
const NCOS_VIRTUAL_DRIVE_API: &str = "";

fn range_file_response(path: &Path, range_header: Option<&str>, content_type: &str) -> tiny_http::ResponseBox {
    use tiny_http::{Header, Response, StatusCode};

    let error_response = |status, message: &str| {
        Response::from_string(message.to_string()).with_status_code(status).boxed()
    };
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return error_response(404, "Media file not found"),
    };
    let total = match file.metadata() {
        Ok(metadata) => metadata.len(),
        Err(_) => return error_response(500, "Could not read wallpaper video metadata"),
    };

    let mut start = 0u64;
    let mut end = total.saturating_sub(1);
    let mut partial = false;
    if let Some(range) = range_header {
        let parsed = range.trim().strip_prefix("bytes=").and_then(|spec| spec.split_once('-'));
        let Some((start_text, end_text)) = parsed else {
            return error_response(416, "Invalid byte range");
        };
        if start_text.is_empty() {
            let Ok(suffix_length) = end_text.parse::<u64>() else { return error_response(416, "Invalid byte range"); };
            if suffix_length == 0 || total == 0 { return error_response(416, "Invalid byte range"); }
            start = total.saturating_sub(suffix_length);
        } else {
            let Ok(parsed_start) = start_text.parse::<u64>() else { return error_response(416, "Invalid byte range"); };
            start = parsed_start;
            if !end_text.is_empty() {
                let Ok(parsed_end) = end_text.parse::<u64>() else { return error_response(416, "Invalid byte range"); };
                end = parsed_end;
            }
        }
        if total == 0 || start >= total || start > end {
            return error_response(416, "Invalid byte range");
        }
        end = end.min(total - 1);
        partial = true;
    }

    let length = if total == 0 { 0 } else { end - start + 1 };
    if length > usize::MAX as u64 || file.seek(SeekFrom::Start(start)).is_err() {
        return error_response(500, "Could not seek media file");
    }
    let mut headers = vec![
        Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()).unwrap(),
        Header::from_bytes(&b"Accept-Ranges"[..], &b"bytes"[..]).unwrap(),
        Header::from_bytes(&b"Content-Length"[..], length.to_string().as_bytes()).unwrap(),
    ];
    if partial {
        headers.push(Header::from_bytes(&b"Content-Range"[..], format!("bytes {}-{}/{}", start, end, total).as_bytes()).unwrap());
    }
    let reader: Box<dyn Read + Send> = Box::new(file.take(length));
    Response::new(StatusCode(if partial { 206 } else { 200 }), headers, reader, Some(length as usize), None).boxed()
}

fn wallpaper_video_info(url: &str, web_dir: &Path) -> Option<(std::path::PathBuf, String)> {
    let encoded_path = url.split('?').next()?.trim_start_matches('/');
    let decoded = urlencoding::decode(encoded_path).ok()?;
    let filename = decoded.strip_prefix("assets/wallpapers/")?;
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') { return None; }
    let path = web_dir.join("assets").join("wallpapers").join(filename);
    if !path.is_file() { return None; }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let content_type = match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "3gp" => "video/3gpp",
        "mpeg" | "mpg" => "video/mpeg",
        "ts" => "video/mp2t",
        _ => return None,
    };
    Some((path, content_type.to_string()))
}

fn virtual_drive_media_info(url: &str) -> Result<(std::path::PathBuf, String), String> {
    let query = url.split_once('?').map(|(_, query)| query).unwrap_or("");
    let mut virtual_path = None;
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else { continue; };
        let key = urlencoding::decode(key).map_err(|_| "Invalid virtual-drive media request.".to_string())?;
        if key == "path" {
            virtual_path = Some(urlencoding::decode(value)
                .map_err(|_| "Invalid virtual-drive media path encoding.".to_string())?.into_owned());
            break;
        }
    }
    let virtual_path = virtual_path.ok_or_else(|| "The virtual-drive media path is missing.".to_string())?;
    let path = poly::virtual_drive::host_file(&virtual_path)?;
    let extension = path.extension().and_then(|value| value.to_str()).unwrap_or("").to_ascii_lowercase();
    let content_type = match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "apng" => "image/apng",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "3gp" => "video/3gpp",
        "mpeg" | "mpg" => "video/mpeg",
        "ts" => "video/mp2t",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "wma" => "audio/x-ms-wma",
        _ => return Err("This file type is not supported by Media Player.".to_string()),
    };
    Ok((path, content_type.to_string()))
}

#[allow(dead_code)]
const GITHUB_REPO: &str = "OpenChatGit/Poly";

#[derive(Parser)]
#[command(name = "poly")]
#[command(about = "Poly - Build native apps with web technologies", long_about = None)]
#[command(disable_version_flag = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
    
    /// Show version and check for updates
    #[arg(short = 'V', long = "version")]
    version: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Start development server with hot reload; --native opens a desktop window
    Dev {
        /// Project directory (default: current directory)
        #[arg(default_value = ".")]
        path: String,
        
        /// Port for dev server
        #[arg(short, long, default_value = "3000")]
        port: u16,
        
        /// Open browser automatically
        #[arg(long)]
        open: bool,

        /// Open the app in its native desktop window with live frontend updates
        #[arg(long)]
        native: bool,
    },
    
    /// Run the application
    Run {
        /// Project directory
        #[arg(default_value = ".")]
        path: String,
        
        /// Run in release mode
        #[arg(long)]
        release: bool,
        
        /// Run as native window (requires --features native)
        #[arg(long)]
        native: bool,
        
        /// Browser mode: UI WebView + Content WebView (for browser-like apps)
        #[arg(long)]
        browser: bool,
        
        /// UI height in pixels for browser mode (default: 80)
        #[arg(long, default_value = "80")]
        ui_height: u32,
    },
    
    /// Build the application
    Build {
        /// Project directory
        #[arg(default_value = ".")]
        path: String,
        
        /// Target platform (windows, macos, linux, current)
        #[arg(short, long, default_value = "current")]
        target: String,
        
        /// Release build (optimized)
        #[arg(long)]
        release: bool,
        
        /// Create installer/package
        #[arg(long)]
        installer: bool,

        /// Installer format for --installer (macos: dmg, pkg; windows: exe; linux: appimage)
        #[arg(long, value_name = "FORMAT")]
        installer_format: Option<String>,
        
        /// Sign the executable (requires certificate)
        #[arg(long)]
        sign: bool,
        
        /// Generate GitHub Actions CI workflow
        #[arg(long)]
        ci: bool,
    },

    /// Package the CEF runtime and a Poly project into a deployable folder
    #[cfg(feature = "cef-build-util")]
    CefBundle {
        /// Poly project directory to place inside the bundle
        #[arg(default_value = ".")]
        path: String,

        /// Output directory (defaults to <project>/dist/cef)
        #[arg(short, long)]
        output: Option<String>,

        /// Use the release Poly executable
        #[arg(long)]
        release: bool,
    },
    
    /// Create a new Poly project
    New {
        /// Project name
        name: String,
        
        /// Project template (app, react, svelte, vue, preact)
        #[arg(short, long, default_value = "app")]
        template: String,
        #[arg(long, conflicts_with_all = ["svelte", "vue", "preact"])]
        react: bool,
        #[arg(long, conflicts_with_all = ["react", "vue", "preact"])]
        svelte: bool,
        #[arg(long, conflicts_with_all = ["react", "svelte", "preact"])]
        vue: bool,
        #[arg(long, conflicts_with_all = ["react", "svelte", "vue"])]
        preact: bool,
        /// Create files without running npm install
        #[arg(long)]
        no_install: bool,
    },
    
    /// Initialize Poly in existing directory
    Init {
        /// Project template (app, react, svelte, vue, preact)
        #[arg(default_value = "app")]
        template: String,
        #[arg(long, conflicts_with_all = ["svelte", "vue", "preact"])]
        react: bool,
        #[arg(long, conflicts_with_all = ["react", "vue", "preact"])]
        svelte: bool,
        #[arg(long, conflicts_with_all = ["react", "svelte", "preact"])]
        vue: bool,
        #[arg(long, conflicts_with_all = ["react", "svelte", "vue"])]
        preact: bool,
        /// Create files without running npm install
        #[arg(long)]
        no_install: bool,
    },

    /// Reset Poly-generated scaffold files and initialize the current directory again
    Reinit {
        /// Project template (app, react, svelte, vue, preact)
        #[arg(default_value = "app")]
        template: String,
        #[arg(long, conflicts_with_all = ["svelte", "vue", "preact"])]
        react: bool,
        #[arg(long, conflicts_with_all = ["react", "vue", "preact"])]
        svelte: bool,
        #[arg(long, conflicts_with_all = ["react", "svelte", "preact"])]
        vue: bool,
        #[arg(long, conflicts_with_all = ["react", "svelte", "vue"])]
        preact: bool,
        /// Create files without running npm install
        #[arg(long)]
        no_install: bool,
        /// Skip the confirmation prompt
        #[arg(short = 'y', long)]
        yes: bool,
    },
    
    /// Check for updates
    Update,
    
    /// Add an npm package for JavaScript imports
    Add {
        /// Package name (e.g., alpinejs, chart.js, three)
        package: String,
        
        /// Specific version (default: latest)
        #[arg(short, long)]
        version: Option<String>,
    },
    
    /// Remove a JavaScript package
    Remove {
        /// Package name to remove
        package: String,
    },
    
    /// Install npm packages from package-lock.json (legacy projects use poly.lock)
    Install {
        /// Verify hashes without reinstalling
        #[arg(long)]
        verify: bool,
    },
    
    /// Show agent-oriented Poly usage guidance (JSON by default)
    AiInfo {
        /// Output format
        #[arg(short, long, default_value = "json")]
        format: String,
    },
    
    /// Open a URL in a new Poly WebView window (internal use)
    #[command(hide = true)]
    OpenUrl {
        /// URL to open
        url: String,
        
        /// Window title
        #[arg(long, default_value = "Poly Browser")]
        title: String,
        
        /// Window width
        #[arg(long, default_value = "1024")]
        width: u32,
        
        /// Window height
        #[arg(long, default_value = "768")]
        height: u32,
    },
    
    /// Open browser mode with separate UI and content WebViews (internal use)
    #[command(hide = true)]
    Browser {
        /// Start URL
        #[arg(default_value = "about:blank")]
        url: String,
        
        /// Window title
        #[arg(long, default_value = "Poly Browser")]
        title: String,
        
        /// Window width
        #[arg(long, default_value = "1024")]
        width: u32,
        
        /// Window height
        #[arg(long, default_value = "768")]
        height: u32,
        
        /// UI height (titlebar + nav bar)
        #[arg(long, default_value = "80")]
        ui_height: u32,
        
        /// Path to UI HTML file
        #[arg(long)]
        ui_html: Option<String>,
    },
}

/// Generate concise, agent-oriented Poly usage guidance.
fn generate_ai_info(format: &str) {
    let info = serde_json::json!({
        "poly_version": VERSION,
        "description": "Poly is an experimental Rust desktop framework for HTML, CSS, and JavaScript frontends.",
        "agent_guidance": [
            "Inspect poly.toml, package.json, the frontend entry point, and the installed Poly version before making assumptions.",
            "Initialize an existing folder with `poly init`; refresh its generated scaffold with `poly reinit`; create a new project with `poly new <name>`. Templates are app, react, svelte, vue, and preact.",
            "Add JavaScript libraries with `poly add <package>` or npm. New projects use package.json, package-lock.json, Vite, and standard ES module imports. Do not add CDN scripts or runtime library injection.",
            "For a plain HTML project, the generated Vite entry is web/src/main.js. Framework templates use their generated source entry. Inspect existing Vite configuration before changing it.",
            "Use `poly dev` for frontend development, `poly dev --native` for a native window with live frontend updates, `poly build` to package, and `poly run --native` to launch the native app.",
            "Poly JavaScript native APIs are asynchronous. Check the API guide for exact names, options, return values, permissions, and Native Mode requirements. Handle rejected calls.",
            "Native desktop support currently targets Windows. macOS and Linux are incomplete; experimental or feature-gated APIs must not be presented as universally available.",
            "Poly is experimental and not production-ready. Prefer documented APIs, preserve existing project conventions, and report platform or feature limitations instead of inventing support."
        ],
        "quick_start": {
            "initialize_current_folder": "poly init",
            "refresh_current_scaffold": "poly reinit --svelte",
            "create_react_project": "poly new my-app --react",
            "add_library": "poly add lucide",
            "import_example": "import { exportedName } from 'package-name';",
            "dev_server": "poly dev",
            "native_dev_window": "poly dev --native",
            "build": "poly build",
            "run_native": "poly run --native"
        },
        "frontend_package_workflow": {
            "manifest": "package.json",
            "lockfile": "package-lock.json",
            "bundler": "Vite",
            "recommended_commands": ["poly add <package>", "poly remove <package>", "poly install"],
            "legacy_note": "Existing projects using poly.lock and packages/ remain supported by the legacy direct-download workflow. Do not use that workflow for new module imports."
        },
        "native_api_notes": [
            "The `poly` JavaScript bridge is available in Poly's native runtime; browser-only development may not provide native operations.",
            "Use the API guide as the source of truth instead of assuming browser APIs and similarly named Poly APIs are interchangeable.",
            "Filesystem permissions and platform support vary by API. Do not claim arbitrary Rust sidecars or JavaScript plugins are sandboxed."
        ],
        "documentation": {
            "javascript_api_and_developer_guide": "docs/API.md",
            "framework_guide": "poly/docs/FRAMEWORK_API.md",
            "rust_api_map": "poly/docs/RUST_API.md",
            "cef_backend": "poly/docs/CEF.md",
            "examples": "poly/examples/",
            "cli_options": "poly --help"
        },
        "cli_commands": [
            "poly init [--react|--svelte|--vue|--preact] [--no-install]",
            "poly reinit [--react|--svelte|--vue|--preact] [--no-install] [--yes]",
            "poly new <name> [--template <app|react|svelte|vue|preact>] [--no-install]",
            "poly dev [path] [--native]",
            "poly run [path] [--native] [--release]",
            "poly build [path] [--release] [--target <platform>]",
            "poly add <package> [-v <version>]",
            "poly remove <package>",
            "poly install [--verify]",
            "poly ai-info [--format json|markdown]",
            "poly --version",
            "poly --help"
        ],
        "project_structure": {
            "poly.toml": "Desktop app and web root configuration",
            "package.json": "Frontend npm dependencies and scripts",
            "package-lock.json": "Reproducible npm dependency lockfile",
            "web/": "Plain HTML app root; generated Vite entry is web/src/main.js",
            "src/": "Source entry used by framework templates",
            "assets/": "Project-root static assets; import through Vite or use /assets/... URLs"
        },
        "feature_availability": {
            "native_runtime": "Requires the native feature; standard native support targets Windows.",
            "cef": "Optional renderer with additional runtime and packaging requirements.",
            "experimental_virtual_drive": "Experimental, Windows-first, and feature-gated.",
            "poly_ui": "Incomplete prototype, not part of the standard Poly build."
        }
    });

    match format {
        "json" => {
            println!("{}", serde_json::to_string_pretty(&info).unwrap());
        },
        "markdown" | "md" => {
            println!("# Poly Agent Guide");
            println!();
            println!("**Version:** {}  \n**Status:** Experimental; Windows is the current native target.", VERSION);
            println!();
            println!("## Guidance for coding agents");
            for item in info["agent_guidance"].as_array().unwrap() {
                println!("- {}", item.as_str().unwrap());
            }
            println!();
            println!("## Quick start");
            for (label, key) in [
                ("Initialize the current folder", "initialize_current_folder"),
                ("Create a React project", "create_react_project"),
                ("Add a library", "add_library"),
                ("Dev server", "dev_server"),
                ("Native dev window", "native_dev_window"),
                ("Build", "build"),
                ("Run native", "run_native"),
            ] {
                println!("- **{label}:** `{}`", info["quick_start"][key].as_str().unwrap());
            }
            println!();
            println!("## Frontend dependencies");
            println!("Use npm dependencies recorded in `package.json` and `package-lock.json`. Import packages as ES modules and let Vite bundle them.");
            println!("Legacy projects using `poly.lock` and `packages/` can keep their existing direct-download workflow.");
            println!();
            println!("## Native API and platform limits");
            for item in info["native_api_notes"].as_array().unwrap() {
                println!("- {}", item.as_str().unwrap());
            }
            println!();
            println!("## Documentation");
            for (label, key) in [
                ("JavaScript API and developer guide", "javascript_api_and_developer_guide"),
                ("Framework guide", "framework_guide"),
                ("Rust API map", "rust_api_map"),
                ("CEF backend", "cef_backend"),
                ("Examples", "examples"),
            ] {
                println!("- **{label}:** `{}`", info["documentation"][key].as_str().unwrap());
            }
            println!("- **CLI options:** `poly --help`");
        },
        _ => {
            eprintln!("Unknown format: {}. Use 'json' or 'markdown'", format);
            std::process::exit(1);
        }
    }
}

#[cfg(feature = "cef-build-util")]
fn bundle_cef_project(path: &str, output: Option<&str>, release: bool) -> Result<(), String> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (path, output, release);
        return Err("The CEF bundle command currently supports Windows builds only.".into());
    }

    #[cfg(target_os = "windows")]
    {
        let project = Path::new(path).canonicalize().map_err(|error| format!("Could not resolve project path: {error}"))?;
        let manifest = project.join("poly.toml");
        if !manifest.is_file() {
            return Err(format!("Not a Poly project: {} is missing.", manifest.display()));
        }
        let output = output.map(Path::new).map(Path::to_path_buf)
            .unwrap_or_else(|| project.join("dist").join("cef"));
        fs::create_dir_all(&output).map_err(|error| format!("Could not create bundle directory: {error}"))?;

        let executable_dir = std::env::current_exe().map_err(|error| format!("Could not locate Poly executable: {error}"))?
            .parent().ok_or_else(|| "Poly executable has no parent directory.".to_string())?.to_path_buf();
        let executable = executable_dir.join("poly.exe");
        if !executable.is_file() {
            return Err(format!("CEF-enabled Poly executable was not found at {}. Build with `cargo build -p poly-framework --features cef-build-util{}` first.", executable.display(), if release { " --release" } else { "" }));
        }
        let expected_profile = if release { "release" } else { "debug" };
        if executable_dir.file_name().and_then(|name| name.to_str()) != Some(expected_profile) {
            return Err(format!("The running Poly binary is not from the {expected_profile} profile. Launch the matching build before bundling."));
        }

        cef::build_util::win::bundle(&output, &executable_dir, "poly")
            .map_err(|error| format!("Could not bundle CEF runtime: {error}"))?;

        let bundle = output.join("bundle");
        fs::create_dir_all(&bundle).map_err(|error| format!("Could not create app bundle directory: {error}"))?;
        for name in ["web", "assets", "packages"] {
            let source = project.join(name);
            if source.is_dir() { copy_directory_for_cef(&source, &bundle.join(name))?; }
        }
        fs::copy(&manifest, bundle.join("poly.toml")).map_err(|error| format!("Could not copy poly.toml: {error}"))?;

        println!("CEF app bundle created at {}", output.display());
        println!("The Windows sandbox is not enabled by this package mode; CEF requires its bootstrap DLL entry-point integration for sandboxed builds.");
        Ok(())
    }
}

#[cfg(feature = "cef-build-util")]
fn copy_directory_for_cef(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|error| format!("Could not create {}: {error}", destination.display()))?;
    for entry in fs::read_dir(source).map_err(|error| format!("Could not read {}: {error}", source.display()))? {
        let entry = entry.map_err(|error| error.to_string())?;
        let target = destination.join(entry.file_name());
        if entry.file_type().map_err(|error| error.to_string())?.is_dir() {
            copy_directory_for_cef(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target).map_err(|error| format!("Could not copy {}: {error}", target.display()))?;
        }
    }
    Ok(())
}

fn main() {
    // CEF 148+ requires API version selection before any other CEF entry
    // point in every process, including renderer/GPU subprocesses.
    #[cfg(feature = "cef")]
    let _cef_api_hash = cef::api_hash(cef::sys::CEF_API_VERSION, 0);

    // CEF launches Poly itself for renderer/GPU subprocesses. Route those
    // processes into CEF before Clap parses the CEF-owned --type argument.
    #[cfg(feature = "cef")]
    if std::env::args_os().any(|arg| arg.to_string_lossy().starts_with("--type=")) {
        let args = cef::args::Args::new();
        let exit_code = cef::execute_process(Some(args.as_main_args()), None, std::ptr::null_mut());
        if exit_code >= 0 { std::process::exit(exit_code); }
    }

    let cli = Cli::parse();
    
    // Handle version flag with update check
    if cli.version {
        print_version_with_update_check();
        return;
    }
    
    let result = match cli.command {
        Some(Commands::Dev { path, port, open, native }) => {
            if native {
                run_app_result(&path, false, true, false, 80)
            } else {
                run_dev_server(&path, port, open)
            }
        },
        Some(Commands::Run { path, release, native, browser, ui_height }) => run_app_result(&path, release, native, browser, ui_height),
        Some(Commands::Build { path, target, release, installer, installer_format, sign, ci }) => { 
            if ci {
                build::generate_ci_workflow(Path::new(&path))
            } else {
                build_app(&path, &target, release, installer, installer_format.as_deref(), sign)
            }
        },
        #[cfg(feature = "cef-build-util")]
        Some(Commands::CefBundle { path, output, release }) => bundle_cef_project(&path, output.as_deref(), release),
        Some(Commands::New { name, template, react, svelte, vue, preact, no_install }) => {
            selected_project_template(&template, react, svelte, vue, preact)
                .and_then(|template| create_project(&name, &template, no_install))
        },
        Some(Commands::Init { template, react, svelte, vue, preact, no_install }) => {
            selected_project_template(&template, react, svelte, vue, preact)
                .and_then(|template| init_project(&template, no_install))
        },
        Some(Commands::Reinit { template, react, svelte, vue, preact, no_install, yes }) => {
            selected_project_template(&template, react, svelte, vue, preact)
                .and_then(|template| scaffold::reinit_project(&template, no_install, yes))
        },
        Some(Commands::Update) => { check_for_updates_interactive(); Ok(()) },
        Some(Commands::Add { package, version }) => packages::add_package(&package, version.as_deref()),
        Some(Commands::Remove { package }) => packages::remove_package(&package),
        Some(Commands::Install { verify }) => packages::install_packages(verify),
        Some(Commands::AiInfo { format }) => {
            generate_ai_info(&format);
            Ok(())
        },
        Some(Commands::OpenUrl { url, title, width, height }) => {
            open_url_window(&url, &title, width, height);
            Ok(())
        },
        Some(Commands::Browser { url, title, width, height, ui_height, ui_html }) => {
            run_browser_mode(&url, &title, width, height, ui_height, ui_html);
            Ok(())
        },
        None => {
            // Check if we're running as a bundled app (bundle folder or poly.toml next to exe)
            if let Ok(exe_path) = std::env::current_exe() {
                if let Some(exe_dir) = exe_path.parent() {
                    let bundle_dir = build::bundle_source_dir(exe_dir);
                    let poly_toml = exe_dir.join("poly.toml");
                    let bundle_poly_toml = bundle_dir.join("poly.toml");

                    // A macOS `.app` keeps its data under Contents/Resources. Hand
                    // `run_native_app` the directory that contains `bundle/` so it
                    // resolves the same layout on every platform.
                    let app_root = build::bundle_project_dir(exe_dir).unwrap_or_else(|| exe_dir.to_path_buf());

                    // If bundle exists, run as native app
                    if bundle_dir.exists() && (bundle_poly_toml.exists() || poly_toml.exists()) {
                        // Hide console window on Windows when running as bundled app
                        #[cfg(all(target_os = "windows", feature = "native"))]
                        {
                            use windows::Win32::System::Console::{GetConsoleWindow, FreeConsole};
                            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
                            unsafe {
                                let console = GetConsoleWindow();
                                if !console.0.is_null() {
                                    let _ = ShowWindow(console, SW_HIDE);
                                    FreeConsole().ok();
                                }
                            }
                        }
                        
                        // Run native app from bundle (default: no browser mode, ui_height 80)
                        run_native_app(&app_root, false, false, 80);
                        return;
                    }
                }
            }
            
            Err("No command was provided. Use `poly --help` to see available commands.".into())
        }
    };
    
    if let Err(e) = result {
        eprintln!("\n  {}×{} {}{}Error{}", RED, RESET, BOLD, RED, RESET);
        for line in e.lines() {
            eprintln!("    {}", line);
        }
        std::process::exit(1);
    }
}

/// Print version and check for updates
fn print_version_with_update_check() {
    println!("poly {}", VERSION);
    println!();
    
    // Check for updates
    print!("  {}Checking for updates...{}", DIM, RESET);
    io::stdout().flush().ok();
    
    #[cfg(feature = "native")]
    {
        match poly::check_github_updates(GITHUB_REPO, VERSION) {
            Ok(info) => {
                // Clear the "Checking..." line
                print!("\r                                  \r");
                
                if info.update_available {
                    println!("  {}> New version available:{} {}", GREEN, RESET, info.latest_version);
                    println!();
                    
                    if let Some(notes) = &info.release_notes {
                        let short_notes: String = notes.lines().take(3).collect::<Vec<_>>().join("\n    ");
                        if !short_notes.is_empty() {
                            println!("  {}Release notes:{}", DIM, RESET);
                            println!("    {}", short_notes);
                            println!();
                        }
                    }
                    
                    print!("  {}Download and install now? [y/N]:{} ", CYAN, RESET);
                    io::stdout().flush().ok();
                    
                    let mut input = String::new();
                    if io::stdin().read_line(&mut input).is_ok() {
                        let input = input.trim().to_lowercase();
                        if input == "y" || input == "yes" {
                            println!();
                            download_and_install_update(&info);
                        }
                    }
                } else {
                    println!("  {}>{} You're on the latest version", GREEN, RESET);
                }
            }
            Err(_e) => {
                // Clear the "Checking..." line
                print!("\r                                  \r");
                println!("  {}(Could not check for updates){}", DIM, RESET);
            }
        }
    }
    
    #[cfg(not(feature = "native"))]
    {
        print!("\r                              \r");
        println!("{}(Update check requires native feature){}", DIM, RESET);
    }
}

/// Interactive update check command
fn check_for_updates_interactive() {
    println!();
    println!("  {}POLY{} v{}  {}update{}", CYAN, RESET, VERSION, DIM, RESET);
    println!();
    
    print!("  {}Checking for updates...{}", DIM, RESET);
    io::stdout().flush().ok();
    
    #[cfg(feature = "native")]
    {
        match poly::check_github_updates(GITHUB_REPO, VERSION) {
            Ok(info) => {
                print!("\r                                    \r");
                
                if info.update_available {
                    println!("  {}>{} New version available: {}{}{}", 
                        GREEN, RESET, BOLD, info.latest_version, RESET);
                    println!("  {}>{} Current version: {}", DIM, RESET, VERSION);
                    
                    if let Some(notes) = &info.release_notes {
                        println!();
                        println!("  {}Release notes:{}", DIM, RESET);
                        for line in notes.lines().take(10) {
                            println!("  {}", line);
                        }
                    }
                    
                    println!();
                    print!("  {}Download and install? [y/N]:{} ", CYAN, RESET);
                    io::stdout().flush().ok();
                    
                    let mut input = String::new();
                    if io::stdin().read_line(&mut input).is_ok() {
                        let input = input.trim().to_lowercase();
                        if input == "y" || input == "yes" {
                            println!();
                            download_and_install_update(&info);
                        } else {
                            println!();
                            println!("  {}Update cancelled.{}", DIM, RESET);
                        }
                    }
                } else {
                    println!("  {}>{} You're already on the latest version ({})", 
                        GREEN, RESET, VERSION);
                }
            }
            Err(e) => {
                print!("\r                                    \r");
                println!("  {}>{} {}Failed to check for updates:{} {}", RED, RESET, RED, RESET, e);
            }
        }
    }
    
    #[cfg(not(feature = "native"))]
    {
        print!("\r                                    \r");
        println!("  {}>{} Update check requires native feature", YELLOW, RESET);
        println!("  {}>{} Rebuild with: cargo install --path poly --features native", DIM, RESET);
    }
    
    println!();
}

/// Download and install update
#[cfg(feature = "native")]
fn download_and_install_update(info: &poly::UpdateInfo) {
    if let Some(url) = &info.download_url {
        print!("  {}Downloading update...{}", DIM, RESET);
        io::stdout().flush().ok();
        
        // Progress callback
        let progress = |downloaded: u64, total: u64| {
            if total > 0 {
                let percent = downloaded.saturating_mul(100).checked_div(total).unwrap_or(0);
                print!("\r  {}Downloading update... {}%{}", DIM, percent, RESET);
                io::stdout().flush().ok();
            }
        };
        
        match poly::download_update(url, Some(Box::new(progress))) {
            Ok(path) => {
                println!("\r  {}>{} Downloaded to: {}                    ", GREEN, RESET, path.display());
                print!("  {}Installing...{}", DIM, RESET);
                io::stdout().flush().ok();
                
                match poly::install_update(&path) {
                    Ok(_) => {
                        println!("\r  {}>{} Update installed successfully!          ", GREEN, RESET);
                        println!("  {}>{} Please restart Poly to use the new version.", DIM, RESET);
                    }
                    Err(e) => {
                        println!("\r  {}>{} {}Installation failed:{} {}          ", RED, RESET, RED, RESET, e);
                        println!("  {}>{} You can manually install from: {}", DIM, RESET, path.display());
                    }
                }
            }
            Err(e) => {
                println!("\r  {}>{} {}Download failed:{} {}          ", RED, RESET, RED, RESET, e);
            }
        }
    } else {
        println!("  {}>{} {}No download URL available for your platform{}", YELLOW, RESET, YELLOW, RESET);
        println!("  {}>{} Please download manually from GitHub", DIM, RESET);
    }
}

#[cfg(not(feature = "native"))]
#[allow(dead_code)]
fn download_and_install_update(_info: &poly::UpdateInfo) {
    println!("  {}>{} Update requires native feature", YELLOW, RESET);
}

/// Find a free port to use for the local server
fn find_free_port() -> Option<u16> {
    use std::net::TcpListener;
    
    // Try to bind to port 0 to get a random free port
    if let Ok(listener) = TcpListener::bind("127.0.0.1:0") {
        if let Ok(addr) = listener.local_addr() {
            return Some(addr.port());
        }
    }
    
    // Fallback: try common ports
    for port in [9473, 9474, 9475, 9476, 9477, 9478, 9479, 9480] {
        if TcpListener::bind(format!("127.0.0.1:{}", port)).is_ok() {
            return Some(port);
        }
    }
    
    None
}
