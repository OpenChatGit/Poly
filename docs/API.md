# Poly API & Developer Guide

**Current release:** 0.5.16 · **Last reviewed:** 2026-11

> [!WARNING]
> **Work in progress:** this guide is not a complete or guaranteed up-to-date specification. Some APIs are platform-dependent, and a few features are unfinished or have known limitations. Verify behavior on the target platform before relying on it.
>
> The default Wry runtime builds for Windows x64, Linux x64, and macOS x64/ARM64; native APIs and dependencies vary by OS. The NCOS Virtual Drive and native app embedding are Windows-only and experimental. WebView permission responses, ZIP self-updates, and Linux code signing are not implemented. Poly does not sandbox native executables or arbitrary installer side effects.

## Quick Start

Create a starter app with a web framework:

```sh
poly init --react
# or: --svelte, --vue, --preact
poly dev
poly build
poly run --native
```

Use `poly init --no-install` to create the project without running `npm install`. You can also create a new directory with `poly new my-app --svelte`. See [CLI and Project Templates](#cli-and-project-templates) for details.

## Build Features and Support

| Capability | Enable with | Status / notes |
|---|---|---|
| Standard desktop framework | enabled by default | `native` is a default feature, so a plain `cargo build` produces a working CLI. Disable with `--no-default-features`. |
| NCOS Virtual Drive and native app install flow | `--features experimental-virtual-drive` | Experimental; Windows is the first backend. See [Virtual Drive](#ncos-virtual-drive-layout). |
| CEF renderer | `--features cef` | Optional; the matching CEF runtime must be packaged. See [CEF setup](../poly/docs/CEF.md). |
| `poly-ui` crate | separate workspace package | Incomplete prototype; layout and renderer work remains. |

The usual local install command is `cargo install --path poly`. The `native` feature is on by default, so it does not need to be named explicitly. Add experimental features only when you intend to use them. The package is named `poly-framework` on crates.io because `poly` is already registered there.

## API Availability

Poly exposes browser-facing APIs through the global `poly` object. Methods that create native windows, trays, or WebViews require Native Mode. The development server may provide a browser-side implementation for common APIs, but it does not reproduce every native OS behavior.

| API area | Requirement |
|---|---|
| Dialogs, filesystem, clipboard, notifications, shell, app, OS | Poly development server or Native Mode; exact behavior depends on the host. |
| Window management, system tray, WebView, MultiView | Native Mode. |
| `poly.cef.*` | Build with `cef`; package the matching CEF runtime. |
| `poly.ncos.drive.*` and NCOS installer APIs | Build with `native experimental-virtual-drive`; experimental, Windows-first. |

## Table of Contents

- [Overview](#overview)
- [CLI and Project Templates](#cli-and-project-templates)
- [Build Features and Support](#build-features-and-support)
- [API Availability](#api-availability)
- Core APIs
  - [Window Control](#window-control)
    - [NCOS Native App Windows](#ncos-native-app-windows)
    - [NCOS Virtual Drive Layout and API](#ncos-virtual-drive-layout)
    - [App Permissions](#app-permissions)
    - [Custom Titlebar](#custom-titlebar-example)
  - [Multi-Window](#multi-window)
  - [Shell API](#shell-api)
  - [App API](#app-api)
  - [OS API](#os-api)
  - [Clipboard](#clipboard)
  - [Notifications](#notifications)
  - [Dialogs](#dialogs)
  - [File System](#file-system)
  - [Deep Links](#deep-links)
  - [System Tray](#system-tray)
  - [Auto-Updater](#auto-updater)
  - [AI/LLM Integration](#aillm-integration)
  - [IPC (System APIs)](#ipc-system-apis)
- Project configuration and delivery
  - [Configuration (`poly.toml`)](#configuration-polytoml)
  - [Building Apps](#building-apps)
  - [Code Signing](#code-signing)
  - [Single Instance](#single-instance)
  - [Dev Server Configuration](#dev-server-configuration)
  - [Project Structure](#project-structure)
  - [Package Manager](#package-manager)
- Browser and embedded content
  - [Browser Mode](#browser-mode)
  - [Browser Tab API](#browser-tab-api)
  - [WebView API](#webview-api)
  - [CEF API](#cef-api)
  - [MultiView API](#multiview-api)
- [Known Issues](#known-issues)

---

## Overview

Poly provides browser-facing APIs through the global `poly` object. Most calls are asynchronous and return Promises; check the method description because a few helpers are synchronous or return data directly.

```javascript
const platform = await poly.os.platform();
const home = await poly.os.homedir();
await poly.notification.show('System Info', `${platform} - ${home}`);
```

Calls that fail are generally returned as rejected Promises. Handle errors where OS access, permissions, or platform-specific features can fail:

```javascript
try {
  await poly.fs.write('./data/settings.json', JSON.stringify({ theme: 'dark' }));
} catch (error) {
  console.error('Could not save settings:', error);
}
```

## CLI and Project Templates

`poly init` initializes the current directory. Choose a frontend template to generate Vite configuration, a starter screen, and the corresponding package manifest:

```sh
poly init --react
poly init --svelte
poly init --vue
poly init --preact
```

Use `poly reinit` to refresh generated starter files in the current Poly project, with an optional framework such as `poly reinit --svelte`. It asks before changing files; pass `--yes` to skip the prompt. Custom project files and `node_modules` are preserved, while generated framework entries, the starter page, and managed framework dependencies are updated.

Pull requests and pushes to `master` run the cross-platform CI workflow automatically. A version change in `poly/Cargo.toml` pushed to `master` creates a GitHub Release after every platform build and test succeeds; pushing a `v*` tag also triggers release creation.

Each template uses `web/` as its Vite root and writes the production site to `dist/web/`. By default Poly runs `npm install`; pass `--no-install` to skip it. For a new folder, use `poly new my-app --react` (or another supported framework).

For a plain HTML app, use `poly init` without a framework flag. Generated projects include `poly.toml`, `assets/icon.png`, a web entry page, and a centered starter screen with the Poly logo. The generated `icon_path` sets the same logo as the native window icon shown by the operating-system titlebar.

```sh
poly dev       # browser development server; Vite for frontend imports and HMR
poly dev --native # desktop development window with live frontend updates
poly build     # build frontend when configured, then package the desktop app
poly run       # launch the app
```

Use `poly dev --native` while developing a desktop app. It opens the native Poly window against the editable frontend and starts Vite with HMR when the project has a Vite setup. HTML, CSS, JavaScript, and imported assets update without running `poly build` after each change. `poly run --native` also uses the live frontend unless `--release` is set or the app is running from a packaged bundle.

`poly dev` reports its backend and Vite URLs. If the configured backend port is already served by another process, Poly selects a free port and reports the change. It chooses an available Vite port and passes it to Vite with strict port handling, avoiding accidental connections to another project's server.

Run `poly ai-info` for machine-readable agent guidance, or `poly ai-info --format markdown` for a readable version with the current project workflow, platform limits, and documentation paths.


---

## Rust Sidecar Plugins

Poly can build and invoke app plugins written in Rust as separate native executables. This avoids loading compiler-sensitive Rust dynamic libraries into the Poly process.

Declare an enabled plugin's native target in its `web/plugins/<id>/manifest.json`:

```json
"native": {
  "runtime": "rust-sidecar",
  "crate": "native/Cargo.toml",
  "binary": "my-plugin-native",
  "executable": "native/bin/my-plugin-native.exe"
}
```

`poly build` compiles enabled sidecars in release mode and stages them with the web bundle. During development, the runtime builds the crate on first use if the staged executable is missing. A sidecar receives one JSON request on stdin with `method` and `args`, then writes one JSON object to stdout with either `result` or `error`. Frontend plugins invoke it with `window.dawnPluginHost.invokeNative(pluginId, method, args)`.

Sidecars are native programs and should be treated like installed application code. Only enable plugins whose Rust source you trust.

## Window Control

Poly does not create a `window.poly` or `polyWindow` global. Import the current-window API in your frontend module, as you would with Tauri or Electron:

```javascript
import { getCurrentWindow } from './poly.js';

const appWindow = getCurrentWindow();
appWindow.minimize();
appWindow.maximize();
appWindow.close();
```

The current-window API sends commands through the native WebView IPC channel. It works in Poly's native desktop window; it does not use Poly's managed-window registry, so the main window is never looked up using a fabricated window ID. `appWindow.restore()` restores the window, and `appWindow.startDragging()` starts dragging a custom titlebar.

```javascript
titlebar.addEventListener('mousedown', event => {
  if (event.button === 0 && !event.target.closest('button')) appWindow.startDragging();
});
```

### F11 Fullscreen Shortcut

Native Poly windows toggle borderless fullscreen when the user presses **F11**. This works in the app's main WebView and Poly-managed WebViews. If the window was maximized before entering fullscreen, Poly restores that maximized state when fullscreen is exited.

The same behavior is available for windows created with `poly.windows.create()`.

### Extended Window API

These APIs require Native Mode and are not available in the Dev Server.

| Method | Parameters | Returns | Description |
|--------|------------|---------|-------------|
| `poly.window.setTitle(title)` | `string` | `Promise<void>` | Sets the window title |
| `poly.window.getTitle()` | - | `Promise<string>` | Gets the window title |
| `poly.window.center()` | - | `Promise<void>` | Centers the window |
| `poly.window.setSize(w, h)` | `number, number` | `Promise<void>` | Sets window size |
| `poly.window.getSize()` | - | `Promise<{width, height}>` | Gets window size |
| `poly.window.setPosition(x, y)` | `number, number` | `Promise<void>` | Sets window position |
| `poly.window.getPosition()` | - | `Promise<{x, y}>` | Gets window position |
| `poly.window.setMinSize(w, h)` | `number, number` | `Promise<void>` | Sets minimum size |
| `poly.window.setMaxSize(w, h)` | `number, number` | `Promise<void>` | Sets maximum size |
| `poly.window.setAlwaysOnTop(v)` | `boolean` | `Promise<void>` | Window always on top |
| `poly.window.setFullscreen(v)` | `boolean` | `Promise<void>` | Fullscreen mode on/off |
| `poly.window.isFullscreen()` | - | `Promise<boolean>` | Checks fullscreen mode |
| `poly.window.isMaximized()` | - | `Promise<boolean>` | Checks if maximized |
| `poly.window.isMinimized()` | - | `Promise<boolean>` | Checks if minimized |

```javascript
// Example: Configure window
await poly.window.setTitle('My App - Document.txt');
await poly.window.setSize(1200, 800);
await poly.window.center();
await poly.window.setMinSize(800, 600);
```

### NCOS Native App Windows

NCOS can host a Windows application's existing top-level window inside a managed NCOS window. Native apps declare who owns the window chrome through `window.chrome` in their app manifest:

- `"ncos"` (default) removes the native caption and uses the NCOS titlebar, controls, placement, resizing, visibility, and taskbar lifecycle. Installer windows use this mode.
- `"app"` preserves the native app's chrome and uses the full NCOS window area for the hosted HWND, with no visible NCOS frame beneath it.

Native apps are Windows-only and require Poly Native Mode. Register an app with `runtime: "native"` and an NCOS virtual path under `C:/System/Apps/<app-id>/Program`; NCOS routes that registered executable through the native window manager automatically. The launcher verifies the requested path against the app registration and refuses executable paths outside that NCOS folder.

```javascript
window.ncosOS.appManager.register({
  id: 'my-editor',
  label: 'My Editor',
  icon: './assets/editor.png',
  runtime: 'native',
  executable: 'C:/System/Apps/my-editor/Program/editor.exe',
  arguments: [],
  window: { chrome: 'app' },
});

// The same registered app can be launched by NCOS shell integrations:
await window.ncosDesktop.nativeApps.launch({
  appId: 'my-editor',
  executablePath: 'C:/System/Apps/my-editor/Program/editor.exe',
  arguments: [],
  label: 'My Editor',
});
```

Window attachment uses the Windows HWND parent relationship. Poly tracks the main visible window and periodically discovers visible owned dialogs, embedding those in the same app surface and keeping their position in sync. Independent secondary windows still require per-app validation. DPI-awareness changes, child-window limitations, and native popups can vary by application.

Poly's `NativeConfig` keeps the legacy PolyView helper enabled by default for compatibility. NCOS disables that helper for its own shell because its app windows use Poly's native app host.

Native window embedding and an NCOS executable path do not automatically contain installer side effects. Poly's current native processes still run with the user's Windows permissions, so the NCOS Explorer blocks unregistered EXE installers instead of presenting them as fully NCOS-managed. The intended install model redirects install and profile paths into the NCOS app tree while leaving host CPU, memory, GPU, and OS APIs available. Full tracking and cleanup of arbitrary installer writes to registry or paths outside the selected install/profile folders is not implemented yet.

Poly's app layout has stable logical `Program`, `Data/Roaming`, `Data/Local`, `Data/ProgramData`, and `Data/Temp` folders. The first native backend is Windows: at app launch, Poly points the conventional `APPDATA`, `LOCALAPPDATA`, `PROGRAMDATA`, `TEMP`, and `TMP` environment variables into those NCOS folders. This is a compatibility redirection for apps that use those environment variables; it is not a security sandbox, and programs that resolve Windows known folders through other APIs may still use host locations. The app continues to use the host's CPU, memory, GPU, and other system resources without Poly-imposed quotas. Linux and macOS will map the same logical folders to their platform conventions in later backends.

The NCOS bridge prepares a transaction-specific version folder for installation or repair:

```javascript
const target = await poly.ncos.drive.prepareInstall('my-app', 'install-version-id');
// target.installPath is the physical folder to enter in a Windows installer's custom-path field.
// target.installVirtualPath is the matching NCOS path.
const verified = await poly.ncos.drive.verifyInstall('my-app', 'install-version-id');
// verified.data.executables lists non-empty Windows PE executables in that version.
```

In the NCOS Explorer, opening an unregistered `.exe` starts an install flow: Poly stages a copy under a transaction-specific `Program/Installer` folder, opens the installer in a native NCOS window, and passes the app's NCOS folders through the Windows environment. The previous installed version remains in place during a repair. After the installer exits, Poly requires a non-empty Windows PE executable in the new version folder; Firefox specifically requires `firefox.exe`. The shell registers the app only after this check, then attempts to remove superseded program files. If that cleanup is blocked by the host filesystem, the verified app remains installed and the old files can remain. Failed, cancelled, or incomplete first installs are rolled back; a failed repair removes only its new version and keeps the previous registration and files. Desktop shortcuts can only be created for apps whose install phase is `ready`. The NCOS shell uses the same layout when uninstalling a registered native app: it closes the app process first, then removes that app's `C:/System/Apps/<id>` tree, including its program and profile data.

This is path steering for installers that honor a custom install directory and standard profile environment variables. It does not intercept arbitrary registry writes or applications that resolve host folders through other Windows APIs; those side effects may still land outside NCOS. MSI installers and automatic cleanup of external side effects are not supported by this first Windows flow. Native app tracking follows installer child processes so a small bootstrapper can hand its UI to a secondary process; installer stdout/stderr is captured in `C:/System/Apps/<id>/Data/Temp/installer-output.log` for startup diagnostics.

### NCOS Virtual Drive Layout

The Explorer root lists `System` first. All app folders live under `C:/System/Apps/<id>`. Bundled app content is stored in `Package`, native app files in `Program`, and per-app data in `Data`. Other system folders include `Config`, `Drivers`, `Logs`, `Resources`, `Cache`, and `Temp`. Legacy `C:/Apps` app folders are moved into `C:/System/Apps` when Poly opens the virtual drive; name collisions are preserved under that app's `Legacy` folder rather than overwriting existing files.

#### JavaScript API

The bridge is available only when Poly is built with `native experimental-virtual-drive`. It is experimental and currently Windows-first.

| Method | Purpose |
|---|---|
| `poly.ncos.drive.list(path = 'C:/')` | List a virtual directory. |
| `poly.ncos.drive.readText(path)` | Read a UTF-8 text file. |
| `poly.ncos.drive.writeText(path, contents)` | Write a UTF-8 text file. |
| `poly.ncos.drive.createDirectory(path)` | Create a directory. |
| `poly.ncos.drive.delete(path)` | Delete a virtual path. |
| `poly.ncos.drive.forApp(appId)` | Return the same file operations scoped to that app's `Data` directory. |
| `poly.ncos.drive.prepareInstall(appId, versionId)` | Prepare an isolated version directory for an install or repair. |
| `poly.ncos.drive.verifyInstall(appId, versionId)` | Check the staged install and report executable files. |

Use `forApp` for app-owned settings and data. It rejects absolute paths, drive changes, and `..` traversal:

```javascript
const appData = poly.ncos.drive.forApp('my-tool');
await appData.createDirectory('settings');
await appData.writeText('settings/preferences.json', JSON.stringify({ theme: 'dark' }));
const preferences = JSON.parse(await appData.readText('settings/preferences.json'));
```

The Virtual Drive is a managed host-filesystem layout, not an OS security boundary. Native executables and installers still run with the user's Windows permissions; see the limitations above.

### App permissions

Each standalone Poly app can declare the Poly APIs it needs in its own `poly.toml`. When permissions are enabled, the native bridge rejects undeclared file and network access; filesystem scopes should be as narrow as possible. An explicitly empty `[permissions]` section is deny-all. Omitting the section keeps development mode permissive for compatibility.

```toml
[permissions]
enabled = true
audit_log = true
permissions = [
  "fs:read:./data",
  "fs:write:./data",
  "http:api.example.com",
]
```

The file permissions guard calls through `poly.fs.*` and database file access. They do not sandbox arbitrary code that uses its own OS APIs or restrict the NCOS virtual-drive bridge. Native EXEs retain access to the PC's normal system resources. NCOS installation path steering is documented above; it does not claim to intercept arbitrary host filesystem or registry writes.

### Custom Titlebar Example

Complete example of a custom titlebar for frameless windows:

```html
<!DOCTYPE html>
<html>
<head>
  <style>
    * { margin: 0; padding: 0; box-sizing: border-box; }
    body { background: #1a1a1f; color: #fff; font-family: system-ui; }
    
    .titlebar {
      height: 32px;
      background: #0f0f1a;
      display: flex;
      justify-content: space-between;
      align-items: center;
      padding: 0 12px;
      user-select: none;
      -webkit-app-region: drag;
    }
    
    .titlebar-title { font-size: 12px; color: #888; }
    .titlebar-buttons { display: flex; gap: 4px; -webkit-app-region: no-drag; }
    
    .titlebar-btn {
      width: 28px; height: 24px;
      border: none; background: transparent;
      color: #888; cursor: pointer;
      font-size: 12px; border-radius: 4px;
    }
    .titlebar-btn:hover { background: rgba(255,255,255,0.1); color: #fff; }
    .titlebar-btn.close:hover { background: #e81123; }
    
    .content { padding: 20px; }
  </style>
</head>
<body>
  <div class="titlebar" data-poly-window-drag>
    <div class="titlebar-title">My App</div>
    <div class="titlebar-buttons">
      <button class="titlebar-btn" data-poly-window-action="minimize">─</button>
      <button class="titlebar-btn" data-poly-window-action="maximize">□</button>
      <button class="titlebar-btn close" data-poly-window-action="close">✕</button>
    </div>
  </div>
  
  <div class="content">
    <h1>Welcome</h1>
    <p>Your app content here</p>
  </div>
  <script type="module">
    import { getCurrentWindow } from './src/poly.js';
    const appWindow = getCurrentWindow();
    document.querySelectorAll('[data-poly-window-action]').forEach(button => {
      button.addEventListener('click', () => appWindow[button.dataset.polyWindowAction]());
    });
    document.querySelectorAll('[data-poly-window-drag]').forEach(titlebar => {
      titlebar.addEventListener('mousedown', event => {
        if (event.button === 0 && !event.target.closest('button')) appWindow.startDragging();
      });
    });
  </script>
</body>
</html>
```

---

## Multi-Window

Create and manage multiple windows.

### `poly.windows.create(options)`

Creates a new window.

**Parameters:**

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `title` | string | "Poly Window" | Window title |
| `width` | number | 800 | Window width in pixels |
| `height` | number | 600 | Window height in pixels |
| `url` | string | - | URL to load |
| `html` | string | - | HTML content directly |
| `resizable` | boolean | true | Allow resizing |
| `decorations` | boolean | true | Show native titlebar |

**Returns:** `Promise<{ id: number }>` - Window handle

```javascript
// Create window with URL
const win = await poly.windows.create({
  title: 'Settings',
  width: 600,
  height: 400,
  url: 'http://localhost:3000/settings.html'
});

// Frameless window with HTML content
const aboutWin = await poly.windows.create({
  title: 'About',
  width: 400,
  height: 300,
  decorations: false,
  html: `
    <!DOCTYPE html>
    <html>
    <head>
      <style>
        body { margin: 0; background: #1a1a1f; color: #fff; font-family: system-ui; }
        .titlebar { 
          height: 32px; background: #0f0f1a; display: flex;
          justify-content: space-between; align-items: center; padding: 0 12px;
        }
        .content { padding: 20px; text-align: center; }
      </style>
    </head>
    <body>
      <div class="titlebar" data-poly-window-drag>
        <span>About</span>
        <button data-poly-window-action="close" style="background:none;border:none;color:#888;cursor:pointer">✕</button>
      </div>
      <div class="content">
        <h2>My App</h2>
        <p>Version 1.0.0</p>
        <p>Built with Poly</p>
      </div>
      <script type="module">
    import { getCurrentWindow } from './src/poly.js';
    const appWindow = getCurrentWindow();
    document.querySelectorAll('[data-poly-window-action]').forEach(button => {
      button.addEventListener('click', () => appWindow[button.dataset.polyWindowAction]());
    });
    document.querySelectorAll('[data-poly-window-drag]').forEach(titlebar => {
      titlebar.addEventListener('mousedown', event => {
        if (event.button === 0 && !event.target.closest('button')) appWindow.startDragging();
      });
    });
  </script>
</body>
    </html>
  `
});
```

### `poly.windows.close(id)`

Closes a window by its ID.

```javascript
await poly.windows.close(win.id);
```

### `poly.windows.closeAll()`

Closes all created windows.

```javascript
await poly.windows.closeAll();
```

### `poly.windows.list()`

Returns an array of all window IDs.

**Returns:** `Promise<number[]>`

```javascript
const ids = await poly.windows.list();
console.log('Open windows:', ids); // [1, 2, 3]
```

### `poly.windows.count()`

Returns the number of open windows.

**Returns:** `Promise<number>`

```javascript
const count = await poly.windows.count();
console.log(`${count} windows open`);
```

### Extended Window Control

Control individual windows after creation.

#### `poly.windows.minimize(id)`

Minimizes a window.

```javascript
await poly.windows.minimize(win.id);
```

#### `poly.windows.maximize(id)`

Toggles maximize state.

```javascript
await poly.windows.maximize(win.id);
```

#### `poly.windows.restore(id)`

Restores a window from minimized/maximized state.

```javascript
await poly.windows.restore(win.id);
```

#### `poly.windows.show(id)` / `poly.windows.hide(id)`

Shows or hides a window.

```javascript
await poly.windows.hide(win.id);
// Later...
await poly.windows.show(win.id);
```

#### `poly.windows.focus(id)`

Brings a window to front and focuses it.

```javascript
await poly.windows.focus(win.id);
```

#### `poly.windows.setTitle(id, title)`

Changes the window title.

```javascript
await poly.windows.setTitle(win.id, 'New Title');
```

#### `poly.windows.setSize(id, width, height)`

Resizes a window.

```javascript
await poly.windows.setSize(win.id, 800, 600);
```

#### `poly.windows.setPosition(id, x, y)`

Moves a window to specific coordinates.

```javascript
await poly.windows.setPosition(win.id, 100, 100);
```

#### `poly.windows.setAlwaysOnTop(id, value)`

Sets whether window stays on top.

```javascript
await poly.windows.setAlwaysOnTop(win.id, true);
```

#### `poly.windows.setFullscreen(id, value)`

Enters or exits borderless fullscreen mode. Poly preserves and restores a window's maximized state across the transition.

```javascript
await poly.windows.setFullscreen(win.id, true);
```

#### `poly.windows.navigate(id, url)`

Navigates the window's WebView to a URL.

```javascript
await poly.windows.navigate(win.id, 'https://example.com');
```

#### `poly.windows.eval(id, script)`

Executes JavaScript in the window's WebView.

```javascript
await poly.windows.eval(win.id, 'document.body.style.background = "red"');
```

#### `poly.windows.getState(id)`

Gets the current state of a window.

**Returns:**
```javascript
{
  id: number,
  title: string,
  width: number,
  height: number,
  x: number,
  y: number,
  is_visible: boolean,
  is_minimized: boolean,
  is_maximized: boolean,
  is_fullscreen: boolean,
  is_focused: boolean
}
```

```javascript
const state = await poly.windows.getState(win.id);
console.log(`Window at (${state.x}, ${state.y}), size ${state.width}x${state.height}`);
```

### Complete Window Options

All options for `poly.windows.create()`:

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `title` | string | "Poly Window" | Window title |
| `width` | number | 800 | Window width |
| `height` | number | 600 | Window height |
| `min_width` | number | - | Minimum width |
| `min_height` | number | - | Minimum height |
| `max_width` | number | - | Maximum width |
| `max_height` | number | - | Maximum height |
| `url` | string | - | URL to load |
| `html` | string | - | HTML content |
| `resizable` | boolean | true | Allow resizing |
| `decorations` | boolean | false | Show native titlebar |
| `always_on_top` | boolean | false | Stay on top |
| `transparent` | boolean | false | Transparent background |
| `fullscreen` | boolean | false | Start fullscreen |
| `maximized` | boolean | false | Start maximized |
| `visible` | boolean | true | Initially visible |
| `focused` | boolean | true | Initially focused |
| `icon_path` | string | - | Window icon (PNG/JPEG; multi-size ICO on Windows) |
| `background_color` | array | [26,26,26,255] | RGBA background |
| `x` | number | center | Initial X position |
| `y` | number | center | Initial Y position |
| `devtools` | boolean | false | Enable DevTools |

```javascript
// Full example with all options
const win = await poly.windows.create({
  title: 'Advanced Window',
  width: 1200,
  height: 800,
  min_width: 400,
  min_height: 300,
  url: 'http://localhost:3000/app.html',
  resizable: true,
  decorations: false,
  always_on_top: false,
  transparent: false,
  icon_path: 'assets/icon.png',
  background_color: [26, 26, 31, 255],
  x: 100,
  y: 100,
  devtools: true
});
```

### Window Manipulation Guide

After creating a window, you can fully control and modify it using the window ID.

#### Changing Window Properties

```javascript
// Create a window
const win = await poly.windows.create({
  title: 'My Window',
  width: 600,
  height: 400,
  html: '<h1>Hello</h1>'
});

// Change title dynamically
await poly.windows.setTitle(win.id, 'New Title - Updated!');

// Resize the window
await poly.windows.setSize(win.id, 800, 600);

// Move the window
await poly.windows.setPosition(win.id, 100, 100);

// Make it always on top
await poly.windows.setAlwaysOnTop(win.id, true);
```

#### Modifying Window Content

You can change what's displayed in a window after creation:

```javascript
// Navigate to a URL
await poly.windows.navigate(win.id, 'https://example.com');

// Or execute JavaScript to modify the DOM
await poly.windows.eval(win.id, `
  document.body.innerHTML = '<h1>Content Updated!</h1>';
  document.body.style.background = '#1a1a2e';
  document.body.style.color = '#fff';
`);
```

#### Dynamic UI Updates via eval()

The `eval()` method is powerful for updating window content dynamically:

```javascript
// Update a status display
async function updateStatus(windowId, status, color) {
  await poly.windows.eval(windowId, `
    document.getElementById('status').textContent = '${status}';
    document.getElementById('status').style.color = '${color}';
  `);
}

// Show a notification in the window
async function showNotification(windowId, message) {
  await poly.windows.eval(windowId, `
    const notification = document.createElement('div');
    notification.textContent = '${message}';
    notification.style.cssText = 'position:fixed;top:20px;right:20px;background:#4ade80;color:#000;padding:12px 20px;border-radius:8px;';
    document.body.appendChild(notification);
    setTimeout(() => notification.remove(), 3000);
  `);
}

// Usage
await updateStatus(win.id, 'Connected', '#4ade80');
await showNotification(win.id, 'Settings saved!');
```

#### Window State Management

```javascript
// Get current state
const state = await poly.windows.getState(win.id);
console.log(`Position: (${state.x}, ${state.y})`);
console.log(`Size: ${state.width}x${state.height}`);
console.log(`Maximized: ${state.is_maximized}`);

// Control visibility
await poly.windows.hide(win.id);    // Hide window
await poly.windows.show(win.id);    // Show and focus
await poly.windows.focus(win.id);   // Bring to front

// Window state
await poly.windows.minimize(win.id);
await poly.windows.maximize(win.id);
await poly.windows.restore(win.id);
```

#### Complete Example: Settings Window

```javascript
// Create a settings window
let settingsWindow = null;

async function openSettings() {
  // If already open, just focus it
  if (settingsWindow) {
    try {
      await poly.windows.focus(settingsWindow);
      return;
    } catch (e) {
      // Window was closed, create new one
      settingsWindow = null;
    }
  }
  
  const win = await poly.windows.create({
    title: 'Settings',
    width: 500,
    height: 400,
    decorations: false,
    html: `
      <!DOCTYPE html>
      <html>
      <head>
        <style>
          * { margin: 0; padding: 0; box-sizing: border-box; }
          body { background: #1a1a2e; color: #fff; font-family: system-ui; }
          .titlebar {
            height: 36px; background: #16213e;
            display: flex; justify-content: space-between;
            align-items: center; padding: 0 12px;
          }
          .titlebar button {
            background: none; border: none;
            color: #888; cursor: pointer; padding: 4px 8px;
          }
          .titlebar button:hover { color: #fff; }
          .content { padding: 24px; }
          h2 { margin-bottom: 20px; }
          .setting {
            display: flex; justify-content: space-between;
            align-items: center; padding: 12px 0;
            border-bottom: 1px solid #2a2a4e;
          }
          .toggle {
            width: 48px; height: 24px;
            background: #333; border-radius: 12px;
            cursor: pointer; position: relative;
          }
          .toggle.active { background: #4ade80; }
          .toggle::after {
            content: ''; position: absolute;
            width: 20px; height: 20px;
            background: #fff; border-radius: 50%;
            top: 2px; left: 2px; transition: 0.2s;
          }
          .toggle.active::after { left: 26px; }
        </style>
      </head>
      <body>
        <div class="titlebar" data-poly-window-drag>
          <span>⚙️ Settings</span>
          <button data-poly-window-action="close">✕</button>
        </div>
        <div class="content">
          <h2>Preferences</h2>
          <div class="setting">
            <span>Dark Mode</span>
            <div class="toggle active" onclick="this.classList.toggle('active')"></div>
          </div>
          <div class="setting">
            <span>Notifications</span>
            <div class="toggle" onclick="this.classList.toggle('active')"></div>
          </div>
          <div class="setting">
            <span>Auto-Update</span>
            <div class="toggle active" onclick="this.classList.toggle('active')"></div>
          </div>
        </div>
        <script type="module">
    import { getCurrentWindow } from './src/poly.js';
    const appWindow = getCurrentWindow();
    document.querySelectorAll('[data-poly-window-action]').forEach(button => {
      button.addEventListener('click', () => appWindow[button.dataset.polyWindowAction]());
    });
    document.querySelectorAll('[data-poly-window-drag]').forEach(titlebar => {
      titlebar.addEventListener('mousedown', event => {
        if (event.button === 0 && !event.target.closest('button')) appWindow.startDragging();
      });
    });
  </script>
</body>
      </html>
    `
  });
  
  settingsWindow = win.id;
}

// Update settings window title when changes are made
async function markSettingsChanged() {
  if (settingsWindow) {
    await poly.windows.setTitle(settingsWindow, 'Settings *');
  }
}
```

---

## Shell API

Open URLs, files, and folders with the system default application.

### `poly.shell.open(url)`

Opens a URL in the default browser.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `url` | string | The URL to open |

**Returns:** `Promise<boolean>`

```javascript
// Open website
await poly.shell.open('https://github.com/OpenChatGit/Poly');

// Open email
await poly.shell.open('mailto:support@example.com');

// Tel link
await poly.shell.open('tel:+1234567890');
```

### `poly.shell.openPath(path)`

Opens a file path or folder with the default application.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `path` | string | Path to file or folder |

**Returns:** `Promise<boolean>`

```javascript
// Open folder in Explorer/Finder
const home = await poly.os.homedir();
await poly.shell.openPath(home);

// Open file with default application
await poly.shell.openPath('C:\\Users\\User\\Documents\\report.pdf');

// Open downloads folder
const downloads = await poly.app.getPath('downloads');
await poly.shell.openPath(downloads);
```

### `poly.shell.openWith(path, app)`

Opens a file with a specific application.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `path` | string | Path to file |
| `app` | string | Path to application or application name |

**Returns:** `Promise<boolean>`

```javascript
// Open file with specific editor
await poly.shell.openWith('document.txt', 'notepad.exe');

// Open image with specific program
await poly.shell.openWith('image.png', 'C:\\Program Files\\GIMP\\gimp.exe');
```

---

## App API

Information about the application and system paths.

### `poly.app.getVersion()`

Returns the Poly version.

**Returns:** `Promise<string>`

```javascript
const version = await poly.app.getVersion();
console.log('Poly Version:', version); // "0.3.0"
```

### `poly.app.getName()`

Returns the application name (from the executable name).

**Returns:** `Promise<string>`

```javascript
const name = await poly.app.getName();
console.log('App Name:', name); // "demo-app" or "poly"
```

### `poly.app.getPath(name)`

Returns system paths.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `name` | string | Path name (see table) |

**Available Paths:**

| Name | Windows | macOS | Linux |
|------|---------|-------|-------|
| `exe` | Path to .exe | Path to binary | Path to binary |
| `home` | `C:\Users\User` | `/Users/user` | `/home/user` |
| `data` / `appData` | `%APPDATA%` | `~/Library/Application Support` | `~/.local/share` |
| `config` | `%APPDATA%` | `~/Library/Preferences` | `~/.config` |
| `cache` | `%LOCALAPPDATA%\Temp` | `~/Library/Caches` | `~/.cache` |
| `temp` | `%TEMP%` | `/tmp` | `/tmp` |
| `desktop` | `%USERPROFILE%\Desktop` | `~/Desktop` | `~/Desktop` |
| `documents` | `%USERPROFILE%\Documents` | `~/Documents` | `~/Documents` |
| `downloads` | `%USERPROFILE%\Downloads` | `~/Downloads` | `~/Downloads` |

**Returns:** `Promise<string | null>`

```javascript
// Get all important paths
const paths = {
  home: await poly.app.getPath('home'),
  data: await poly.app.getPath('data'),
  config: await poly.app.getPath('config'),
  cache: await poly.app.getPath('cache'),
  desktop: await poly.app.getPath('desktop'),
  documents: await poly.app.getPath('documents'),
  downloads: await poly.app.getPath('downloads'),
  temp: await poly.app.getPath('temp')
};

console.log(paths);
```

### `poly.app.exit(code?)`

Exits the application.

**Parameters:**
| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `code` | number | 0 | Exit code (0 = success) |

```javascript
// Normal exit
await poly.app.exit();

// Exit with error code
await poly.app.exit(1);
```

### `poly.app.relaunch()`

Restarts the application.

```javascript
// Restart after update
await poly.app.relaunch();
```

---

## OS API

Information about the operating system.

### `poly.os.platform()`

Returns the operating system.

**Returns:** `Promise<string>` - `"windows"`, `"macos"`, `"linux"`, or `"unknown"`

```javascript
const platform = await poly.os.platform();

switch (platform) {
  case 'windows':
    console.log('Windows-specific logic');
    break;
  case 'macos':
    console.log('macOS-specific logic');
    break;
  case 'linux':
    console.log('Linux-specific logic');
    break;
}
```

### `poly.os.arch()`

Returns the CPU architecture.

**Returns:** `Promise<string>` - `"x64"`, `"arm64"`, `"x86"`, or `"unknown"`

```javascript
const arch = await poly.os.arch();
console.log('Architecture:', arch); // "x64" or "arm64"
```

### `poly.os.version()`

Returns the OS version.

**Returns:** `Promise<string>`

```javascript
const version = await poly.os.version();
console.log('OS Version:', version);
```

### `poly.os.hostname()`

Returns the computer name.

**Returns:** `Promise<string>`

```javascript
const hostname = await poly.os.hostname();
console.log('Computer:', hostname); // "DESKTOP-ABC123"
```

### `poly.os.homedir()`

Returns the home directory.

**Returns:** `Promise<string>`

```javascript
const home = await poly.os.homedir();
console.log('Home:', home); // "C:\\Users\\User" or "/home/user"
```

### `poly.os.tempdir()`

Returns the temporary directory.

**Returns:** `Promise<string>`

```javascript
const temp = await poly.os.tempdir();
console.log('Temp:', temp);
```

### Complete Example

```javascript
async function getSystemInfo() {
  const info = {
    platform: await poly.os.platform(),
    arch: await poly.os.arch(),
    hostname: await poly.os.hostname(),
    homedir: await poly.os.homedir(),
    tempdir: await poly.os.tempdir()
  };
  
  console.log('System Information:');
  console.log(JSON.stringify(info, null, 2));
  
  return info;
}
```

---

## Clipboard

Read and write the system clipboard.

### `poly.clipboard.read()`

Reads text from the clipboard.

**Returns:** `Promise<string>`

```javascript
const text = await poly.clipboard.read();
console.log('Clipboard:', text);
```

### `poly.clipboard.write(text)`

Writes text to the clipboard.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `text` | string | The text to copy |

**Returns:** `Promise<boolean>`

```javascript
await poly.clipboard.write('Hello World');
console.log('Text copied!');
```

### `poly.clipboard.clear()`

Clears the clipboard.

**Returns:** `Promise<boolean>`

```javascript
await poly.clipboard.clear();
```

### Practical Example

```javascript
// Copy button implementation
async function copyToClipboard(text) {
  try {
    await poly.clipboard.write(text);
    await poly.notification.show('Copied!', 'Text has been copied to clipboard.');
  } catch (e) {
    await poly.dialog.message('Error', 'Copy failed: ' + e.message, 'error');
  }
}

// Paste button implementation
async function pasteFromClipboard() {
  const text = await poly.clipboard.read();
  document.getElementById('input').value = text;
}
```

---

## Notifications

Display native operating system notifications.

### `poly.notification.show(title, body, icon?)`

Shows a notification.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `title` | string | Notification title |
| `body` | string | Message text |
| `icon` | string | (Optional) Path to icon |

**Returns:** `Promise<boolean>`

```javascript
// Simple notification
await poly.notification.show('Download complete', 'Your file has been downloaded');

// With icon
await poly.notification.show(
  'New message',
  'You have received a new message',
  './assets/icon.png'
);
```

### `poly.notification.showWithTimeout(title, body, timeout)`

Shows a notification that automatically dismisses.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `title` | string | Notification title |
| `body` | string | Message text |
| `timeout` | number | Auto-dismiss time in milliseconds |

**Returns:** `Promise<boolean>`

```javascript
// Show notification for 5 seconds
await poly.notification.showWithTimeout('Saved', 'Changes have been saved', 5000);

// Short confirmation (3 seconds)
await poly.notification.showWithTimeout('✓', 'Action successful', 3000);
```

### `poly.notification.openSettings()`

Opens the operating system's notification settings for this app.

On macOS, alerts are enabled per application under System Settings → Notifications,
and the setting starts disabled for a newly installed app. A successful
`poly.notification.show()` therefore does **not** prove the user saw anything: the
macOS notification client reports neither a denial nor a missing identity as an
error. Call this from a "nothing appeared" hint rather than replacing the
notification itself.

On Windows this opens Settings → Notifications. Linux has no per-application
notification permission screen, so the call reports that instead.

**Returns:** `Promise<boolean>`

```javascript
await poly.notification.show('Exported', 'Your file is ready.');

// Give the user a direct route to the setting when a toast may have been hidden.
await poly.notification.openSettings();
```

---

## Dialogs

Native file dialogs and custom in-app dialogs.

### Native File Dialogs

#### `poly.dialog.open(options?)`

Opens a file picker dialog.

**Parameters:**
| Option | Type | Description |
|--------|------|-------------|
| `title` | string | Dialog title |
| `filters` | array | File type filters |

**Returns:** `Promise<string | null>` - Selected file path or null if cancelled

```javascript
// Simple file dialog
const file = await poly.dialog.open();

// With title and filters
const image = await poly.dialog.open({
  title: 'Select Image',
  filters: [['Images', ['png', 'jpg', 'gif']]]
});

if (image) {
  console.log('Selected:', image);
}
```

#### `poly.dialog.openMultiple(options?)`

Opens a dialog for multiple files.

**Returns:** `Promise<string[]>` - Array of selected file paths

```javascript
const files = await poly.dialog.openMultiple({
  title: 'Select Files'
});

console.log(`${files.length} files selected`);
```

#### `poly.dialog.save(options?)`

Opens a save dialog.

**Parameters:**
| Option | Type | Description |
|--------|------|-------------|
| `title` | string | Dialog title |
| `defaultName` | string | Suggested filename |
| `filters` | array | File type filters |

**Returns:** `Promise<string | null>` - Selected save path or null

```javascript
const path = await poly.dialog.save({
  title: 'Save Document',
  defaultName: 'document.txt'
});

if (path) {
  await poly.fs.write(path, documentContent);
}
```

#### `poly.dialog.folder(options?)`

Opens a folder picker dialog.

**Returns:** `Promise<string | null>` - Selected folder path or null

```javascript
const folder = await poly.dialog.folder({
  title: 'Select Output Folder'
});

if (folder) {
  console.log('Folder:', folder);
}
```

### In-App Dialogs

Poly also provides beautiful in-app dialogs that match your app's style.

#### `poly.dialog.message(title, message, level?)`

Shows a message dialog.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `title` | string | Dialog title |
| `message` | string | Message text |
| `level` | string | `'info'`, `'warning'`, or `'error'` |

**Returns:** `Promise<boolean>`

```javascript
// Info dialog
await poly.dialog.message('Success', 'File has been saved!', 'info');

// Warning
await poly.dialog.message('Warning', 'This action cannot be undone', 'warning');

// Error
await poly.dialog.message('Error', 'Could not load file', 'error');
```

#### `poly.dialog.confirm(title, message)`

Shows a confirmation dialog.

**Returns:** `Promise<boolean>` - true if confirmed, false if cancelled

```javascript
const confirmed = await poly.dialog.confirm(
  'Delete file?',
  'Do you really want to delete this file?'
);

if (confirmed) {
  // Delete file
}
```

#### `poly.dialog.custom(options)`

Shows a fully customizable dialog.

**Parameters:**
| Option | Type | Description |
|--------|------|-------------|
| `type` | string | `'info'`, `'warning'`, `'error'`, `'confirm'` |
| `title` | string | Dialog title |
| `message` | string | Message text |
| `buttons` | array | Button definitions |

**Button Definition:**
| Property | Type | Description |
|----------|------|-------------|
| `text` | string | Button text |
| `value` | any | Return value when clicked |
| `primary` | boolean | Primary button style |

**Returns:** `Promise<any>` - Button value or null if closed

```javascript
const result = await poly.dialog.custom({
  type: 'warning',
  title: 'Unsaved Changes',
  message: 'Do you want to save before closing?',
  buttons: [
    { text: 'Discard', value: 'discard' },
    { text: 'Cancel', value: 'cancel' },
    { text: 'Save', value: 'save', primary: true }
  ]
});

switch (result) {
  case 'save':
    await saveFile();
    closeWindow();
    break;
  case 'discard':
    closeWindow();
    break;
  case 'cancel':
    // Do nothing
    break;
}
```

---

## File System

Read and write files.

### `poly.fs.read(path)`

Reads file contents as a string.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `path` | string | Path to file |

**Returns:** `Promise<string>`

```javascript
// Read text file
const content = await poly.fs.read('config.json');
const config = JSON.parse(content);

// Relative paths
const readme = await poly.fs.read('./README.md');

// Absolute paths
const home = await poly.os.homedir();
const notes = await poly.fs.read(`${home}/notes.txt`);
```

### `poly.fs.write(path, content)`

Writes string content to a file.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `path` | string | Path to file |
| `content` | string | Content to write |

**Returns:** `Promise<boolean>`

```javascript
// Save JSON
const config = { theme: 'dark', language: 'en' };
await poly.fs.write('config.json', JSON.stringify(config, null, 2));

// Save text
await poly.fs.write('notes.txt', 'My notes...');
```

### `poly.fs.exists(path)`

Checks if a file or directory exists.

**Returns:** `Promise<boolean>`

```javascript
if (await poly.fs.exists('config.json')) {
  const config = JSON.parse(await poly.fs.read('config.json'));
} else {
  // Create default config
  await poly.fs.write('config.json', '{}');
}
```

### `poly.fs.readDir(path)`

Lists directory contents.

**Returns:** `Promise<Array<{name, path, isDir}>>`

```javascript
const entries = await poly.fs.readDir('./documents');

for (const entry of entries) {
  console.log(`${entry.isDir ? '📁' : '📄'} ${entry.name}`);
}

// Output:
// 📁 Projects
// 📄 notes.txt
// 📄 todo.md
```

### `poly.fs.delete(path)`

Deletes a single file or an empty directory.

Non-empty directories are rejected; there is no recursive delete.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `path` | string | Path to the file or empty directory to delete |

**Returns:** `Promise<boolean>`

Rejects if the path does not exist, so check with `poly.fs.exists` first.

```javascript
const path = 'notes.txt';

if (await poly.fs.exists(path)) {
  await poly.fs.delete(path);
}
```

### Practical Example: Save Settings

```javascript
const SETTINGS_FILE = 'app-settings.json';

// Load settings
async function loadSettings() {
  if (await poly.fs.exists(SETTINGS_FILE)) {
    const content = await poly.fs.read(SETTINGS_FILE);
    return JSON.parse(content);
  }
  return { theme: 'light', fontSize: 14 }; // Defaults
}

// Save settings
async function saveSettings(settings) {
  await poly.fs.write(SETTINGS_FILE, JSON.stringify(settings, null, 2));
}

// Usage
const settings = await loadSettings();
settings.theme = 'dark';
await saveSettings(settings);
```

---

## Deep Links

Register and handle custom URL protocols (e.g., `myapp://action`).

### `poly.deeplink.register(protocol, appName)`

Registers a custom URL protocol in the system registry.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `protocol` | string | Protocol name (e.g., 'myapp' for myapp://) |
| `appName` | string | Display name for the protocol |

**Returns:** `Promise<boolean>`

```javascript
// Register myapp:// protocol
await poly.deeplink.register('myapp', 'My Application');

// Now myapp://anything will open your app
```

### `poly.deeplink.unregister(protocol)`

Removes a URL protocol from the system registry.

**Returns:** `Promise<boolean>`

```javascript
await poly.deeplink.unregister('myapp');
```

### `poly.deeplink.isRegistered(protocol)`

Checks if a protocol is registered.

**Returns:** `Promise<boolean>`

```javascript
const registered = await poly.deeplink.isRegistered('myapp');
if (!registered) {
  await poly.deeplink.register('myapp', 'My App');
}
```

### `poly.deeplink.get()`

Returns the deep link URL that launched the app.

**Returns:** `Promise<string | null>` - The full URL or null

```javascript
const link = await poly.deeplink.get();
if (link) {
  // e.g., myapp://open/document/123
  const url = new URL(link);
  console.log(url.pathname); // /open/document/123
  console.log(url.searchParams.get('id')); // Query parameters
}
```

### `poly.deeplink.has()`

Checks if the app was launched via a deep link.

**Returns:** `Promise<boolean>`

```javascript
if (await poly.deeplink.has()) {
  const link = await poly.deeplink.get();
  handleDeepLink(link);
}
```

### Complete Example

```javascript
// On app startup
async function initDeepLinks() {
  // Register protocol if needed
  if (!await poly.deeplink.isRegistered('myapp')) {
    await poly.deeplink.register('myapp', 'My App');
    console.log('Protocol myapp:// registered');
  }
  
  // Handle deep link if present
  if (await poly.deeplink.has()) {
    const link = await poly.deeplink.get();
    handleDeepLink(link);
  }
}

function handleDeepLink(link) {
  // myapp://action/param1/param2?key=value
  const url = new URL(link);
  
  switch (url.pathname) {
    case '/open':
      const docId = url.searchParams.get('id');
      openDocument(docId);
      break;
      
    case '/settings':
      showSettings();
      break;
      
    case '/share':
      const data = url.searchParams.get('data');
      handleShare(data);
      break;
      
    default:
      console.log('Unknown deep link:', link);
  }
}

// Example URLs:
// myapp://open?id=123
// myapp://settings
// myapp://share?data=hello
```

---

## System Tray

Display an icon in the system tray with a context menu. Configuration is done in `poly.toml`.

### Configuration

```toml
[tray]
enabled = true
tooltip = "My App"
minimize_to_tray = false  # Minimize button hides to tray
close_to_tray = true      # Close button hides to tray instead of exiting

[[tray.menu]]
id = "show"
label = "Show Window"

[[tray.menu]]
id = "separator"

[[tray.menu]]
id = "settings"
label = "Settings"

[[tray.menu]]
id = "separator"

[[tray.menu]]
id = "quit"
label = "Exit"
```

### Special Menu IDs

| ID | Behavior |
|----|----------|
| `show` | Shows and focuses the window |
| `quit` or `exit` | Exits the application |
| `separator` | Adds a separator line |

All other IDs trigger a `polytray` event that you can handle in JavaScript.

### `poly.tray.onMenuClick(callback)`

Listens for clicks on custom tray menu items.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `callback` | function | Callback with the menu ID |

```javascript
poly.tray.onMenuClick((id) => {
  switch (id) {
    case 'settings':
      openSettingsWindow();
      break;
    case 'about':
      showAboutDialog();
      break;
    case 'check-updates':
      checkForUpdates();
      break;
  }
});
```

### `poly.tray.isEnabled()`

Checks if the system tray is enabled.

**Returns:** `Promise<boolean>`

```javascript
if (await poly.tray.isEnabled()) {
  console.log('Tray is active');
}
```

### Tray Behavior

- **`close_to_tray = true`**: Clicking the close button hides the window to tray instead of exiting the app
- **`minimize_to_tray = true`**: Clicking minimize hides to tray instead of minimizing
- **Tray icon click**: Shows and focuses the window
- **Icon**: Uses `assets/icon.png` if available

### Complete Example

```toml
# poly.toml
[package]
name = "My App"
version = "1.0.0"

[window]
width = 1024
height = 768

[tray]
enabled = true
tooltip = "My App - Running in background"
close_to_tray = true
minimize_to_tray = false

[[tray.menu]]
id = "show"
label = "Open Window"

[[tray.menu]]
id = "separator"

[[tray.menu]]
id = "pause"
label = "Pause"

[[tray.menu]]
id = "settings"
label = "Settings..."

[[tray.menu]]
id = "separator"

[[tray.menu]]
id = "quit"
label = "Exit"
```

```javascript
// JavaScript
let isPaused = false;

poly.tray.onMenuClick((id) => {
  switch (id) {
    case 'pause':
      isPaused = !isPaused;
      updateTrayMenu();
      break;
    case 'settings':
      poly.windows.create({
        title: 'Settings',
        width: 500,
        height: 400,
        url: 'settings.html'
      });
      break;
  }
});
```

---

## Auto-Updater

Check for updates and install them from GitHub Releases.

### `poly.updater.checkGithub(repo, currentVersion)`

Checks GitHub for new releases.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `repo` | string | GitHub repository (e.g., 'user/repo') |
| `currentVersion` | string | Current app version |

**Returns:**
```javascript
{
  update_available: boolean,
  latest_version: string,
  current_version: string,
  download_url: string | null,
  release_notes: string | null
}
```

```javascript
const info = await poly.updater.checkGithub('OpenChatGit/Poly', '0.2.6');

if (info.update_available) {
  console.log('New version available:', info.latest_version);
  console.log('Release Notes:', info.release_notes);
}
```

### `poly.updater.checkUrl(url, currentVersion)`

Checks a custom URL for updates.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `url` | string | URL to update info JSON |
| `currentVersion` | string | Current app version |

```javascript
// Custom update server
const info = await poly.updater.checkUrl(
  'https://myapp.com/updates/latest.json',
  '1.0.0'
);
```

### `poly.updater.download(url)`

Downloads an update file.

**Returns:** `Promise<string>` - Path to downloaded file

```javascript
const path = await poly.updater.download(info.download_url);
console.log('Downloaded to:', path);
```

### `poly.updater.install(path)`

Installs a downloaded update.

Supported installer formats depend on the host OS. ZIP and `.tar.gz` CLI release archives are for manual installation and cannot be applied by `poly.updater.install()`. ZIP-based self-replacement is unsupported; use a supported OS installer format instead. Linux signing is also not implemented.

```javascript
await poly.updater.install(path);
// App will restart
```

### `poly.updater.checkAndPrompt(options)`

Convenience method: Checks, prompts user, downloads, and installs.

**Parameters:**
| Option | Type | Description |
|--------|------|-------------|
| `repo` | string | GitHub repository |
| `currentVersion` | string | Current version |

```javascript
// Simplest usage
await poly.updater.checkAndPrompt({
  repo: 'myuser/myapp',
  currentVersion: '1.0.0'
});
```

### Complete Update Example

```javascript
async function checkForUpdates() {
  const currentVersion = await poly.app.getVersion();
  
  try {
    const info = await poly.updater.checkGithub('myuser/myapp', currentVersion);
    
    if (info.update_available) {
      // Ask user
      const shouldUpdate = await poly.dialog.confirm(
        'Update Available',
        `Version ${info.latest_version} is available.\n\n` +
        `Current version: ${currentVersion}\n\n` +
        `${info.release_notes || ''}\n\n` +
        `Download and install now?`
      );
      
      if (shouldUpdate) {
        await poly.notification.show('Update', 'Download starting...');
        
        const downloadPath = await poly.updater.download(info.download_url);
        
        await poly.notification.show('Update', 'Installing...');
        await poly.updater.install(downloadPath);
        // App restarts automatically
      }
    } else {
      await poly.dialog.message(
        'No Update',
        `You are already on the latest version (${currentVersion}).`,
        'info'
      );
    }
  } catch (e) {
    await poly.dialog.message(
      'Update Error',
      'Could not check for updates: ' + e.message,
      'error'
    );
  }
}
```

---

## AI/LLM Integration

Built-in support for AI chat APIs with Ollama, OpenAI, Anthropic, and custom providers.

### `poly.ai.ollama(model, messages, options?)`

Chat with local Ollama. Supports thinking/reasoning for compatible models.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `model` | string | Model name (e.g., 'llama3', 'qwen3', 'deepseek-r1') |
| `messages` | array | Chat messages |
| `options` | object | Optional settings |

**Options:**
| Option | Type | Description |
|--------|------|-------------|
| `temperature` | number | Temperature (0.0 - 2.0, default: 0.7) |
| `maxTokens` | number | Max tokens to generate |
| `think` | boolean | Enable thinking mode (for qwen3, deepseek-r1, etc.) |

```javascript
// Basic usage
const response = await poly.ai.ollama('llama3', [
  { role: 'user', content: 'Explain recursion in one sentence.' }
]);
console.log(response.content);

// With thinking enabled (for reasoning models)
const response = await poly.ai.ollama('qwen3', [
  { role: 'user', content: 'How many r are in strawberry?' }
], { think: true });

console.log(response.thinking); // Reasoning process
console.log(response.content);  // Final answer
```

### `poly.ai.openai(model, messages, apiKey, options?)`

Chat with OpenAI.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `model` | string | Model name (e.g., 'gpt-4', 'gpt-4o', 'gpt-3.5-turbo') |
| `messages` | array | Chat messages |
| `apiKey` | string | OpenAI API key |
| `options` | object | Optional settings |

**Options:**
| Option | Type | Description |
|--------|------|-------------|
| `temperature` | number | Temperature (0.0 - 2.0, default: 0.7) |
| `maxTokens` | number | Max tokens to generate |

```javascript
const response = await poly.ai.openai('gpt-4', [
  { role: 'system', content: 'You are a helpful assistant.' },
  { role: 'user', content: 'What is the capital of Germany?' }
], 'sk-your-api-key');

console.log(response.content);
```

### `poly.ai.anthropic(model, messages, apiKey, options?)`

Chat with Anthropic Claude. Supports extended thinking.

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `model` | string | Model name (e.g., 'claude-3-5-sonnet-20241022') |
| `messages` | array | Chat messages |
| `apiKey` | string | Anthropic API key |
| `options` | object | Optional settings |

**Options:**
| Option | Type | Description |
|--------|------|-------------|
| `temperature` | number | Temperature (0.0 - 2.0, default: 0.7) |
| `maxTokens` | number | Max tokens to generate |
| `enableThinking` | boolean | Enable extended thinking |
| `thinkingBudget` | number | Token budget for thinking (default: 10000) |

```javascript
const response = await poly.ai.anthropic(
  'claude-3-5-sonnet-20241022',
  [{ role: 'user', content: 'Explain quantum computing' }],
  'your-api-key',
  { enableThinking: true, thinkingBudget: 10000 }
);

console.log(response.thinking); // Thinking process
console.log(response.content);  // Final answer
```

### `poly.ai.custom(baseUrl, model, messages, options?)`

Chat with OpenAI-compatible APIs (LM Studio, LocalAI, vLLM, etc).

**Parameters:**
| Parameter | Type | Description |
|-----------|------|-------------|
| `baseUrl` | string | API base URL |
| `model` | string | Model name |
| `messages` | array | Chat messages |
| `options` | object | Optional settings |

```javascript
const response = await poly.ai.custom(
  'http://localhost:1234/v1',
  'local-model',
  [{ role: 'user', content: 'Hello!' }],
  { temperature: 0.5 }
);
```

### `poly.ai.chat(options)`

Generic chat function with full control over provider and settings.

**Options:**
| Option | Type | Description |
|--------|------|-------------|
| `provider` | string | 'ollama', 'openai', 'anthropic', or 'custom' |
| `model` | string | Model name |
| `messages` | array | Chat messages |
| `baseUrl` | string | Custom API URL (optional) |
| `apiKey` | string | API key (for OpenAI/Anthropic) |
| `temperature` | number | Temperature |
| `maxTokens` | number | Max tokens |
| `enableThinking` | boolean | Enable thinking |
| `thinkingBudget` | number | Thinking token budget |

```javascript
const response = await poly.ai.chat({
  provider: 'ollama',
  model: 'qwen3',
  messages: [{ role: 'user', content: 'Hello!' }],
  temperature: 0.7,
  enableThinking: true
});
```

### `poly.ai.checkOllama()`

Checks if Ollama is running locally.

**Returns:** `Promise<boolean>`

```javascript
if (await poly.ai.checkOllama()) {
  console.log('Ollama is available');
}
```

### `poly.ai.listModels()`

Lists available Ollama models.

**Returns:** `Promise<string[]>`

```javascript
const models = await poly.ai.listModels();
console.log('Available models:', models);
// ['llama3', 'qwen3', 'deepseek-r1', 'codellama']
```

### Response Format

All AI methods return a response object:

```javascript
{
  content: "The answer...",      // Main response text
  thinking: "Let me think...",   // Reasoning (if enabled, null otherwise)
  model: "qwen3",                // Model used
  usage: {                       // Token usage (if available)
    prompt_tokens: 10,
    completion_tokens: 50,
    total_tokens: 60
  }
}
```

---

## IPC (System APIs)

`poly.invoke(name, args)` is reserved for framework system APIs exposed by the JavaScript bridge. Application logic belongs in your JavaScript modules and can import regular npm packages. Poly no longer embeds or executes a custom source language.

## Configuration (poly.toml)

Complete reference for all configuration options. Poly reads all settings from `poly.toml` - no hardcoded values.

### Basic Structure

```toml
[package]
name = "My App"
version = "1.0.0"
description = "An awesome app"
author = "Your Name"

[web]
dir = "web"

[window]
title = "My App"
width = 1024
height = 768
resizable = true
background_color = "#1a1a1a"
transparent = false
decorations = true
always_on_top = false
fullscreen = false
# min_width = 400
# min_height = 300
# max_width = 1920
# max_height = 1080
# default_popup_width = 800
# default_popup_height = 600

[dev]
port = 3000
devtools = false
reload_interval = 2000

[network]
timeout = 30
# user_agent = "Mozilla/5.0 ..."
max_body_size = 50000000

[app]
notification_timeout = 5000

[tray]
enabled = false
tooltip = "My App"
# icon_path = "assets/icon.png"
icon_size = 32
minimize_to_tray = false
close_to_tray = false

[browser]
# ui_height = 80
# width = 1200
# height = 800

[build]
icon_size = 64
# icon_path = "assets/icon.png"

[signing.windows]
certificate = "path/to/cert.pfx"
timestamp_url = "http://timestamp.digicert.com"

[signing.macos]
identity = "Developer ID Application: Name (TEAMID)"
team_id = "YOURTEAMID"

```

### [package] Section

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `name` | string | "Poly App" | App name (used as window title if not set) |
| `version` | string | "0.1.0" | App version |
| `description` | string | - | Description |
| `author` | string | - | Author |

### [web] Section

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `dir` | string | "web" | Directory containing web assets |

### [window] Section

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `title` | string | package.name | Window title |
| `width` | number | 1024 | Window width in pixels |
| `height` | number | 768 | Window height in pixels |
| `resizable` | boolean | true | Allow window resizing |
| `background_color` | string | "#1a1a1a" | Background color (hex) |
| `transparent` | boolean | false | Transparent window background |
| `decorations` | boolean | true | Show native titlebar |
| `always_on_top` | boolean | false | Window always on top |
| `fullscreen` | boolean | false | Start in fullscreen |
| `icon_path` | string | - | Path to window icon (PNG/JPEG; use a multi-size ICO on Windows for the titlebar) |
| `min_width` | number | - | Minimum window width |
| `min_height` | number | - | Minimum window height |
| `max_width` | number | - | Maximum window width |
| `max_height` | number | - | Maximum window height |
| `default_popup_width` | number | 800 | Default width for popup windows |
| `default_popup_height` | number | 600 | Default height for popup windows |

### [dev] Section

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `port` | number | 3000 | Preferred port for the development server; Poly moves to a free port when it is unavailable. Release runs and packaged apps always use an OS-assigned port |
| `devtools` | boolean | false | Enable DevTools in native mode |
| `reload_interval` | number | 2000 | Hot reload polling interval (ms) |
Lucide and other SVG icons used inside the page are rendered by the WebView as vector graphics; Poly does not rasterize those HTML icons. Native window and tray icons use the operating system's image pipeline: use PNG for cross-platform assets and a multi-size ICO on Windows. SVG is a source format for generating native icon sets, not a native titlebar icon format.

### [network] Section

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `timeout` | number | 30 | HTTP request timeout in seconds |
| `user_agent` | string | Chrome UA | Custom User-Agent string |
| `max_body_size` | number | 50000000 | Max response body size in bytes |

### [app] Section

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `notification_timeout` | number | 5000 | Default notification timeout (ms) |

### [tray] Section

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `enabled` | boolean | false | Enable system tray |
| `tooltip` | string | package.name | Tooltip on hover |
| `icon_path` | string | - | Path to tray icon (PNG/JPEG; ICO is also decoded when available); scaled proportionally for the tray |
| `icon_size` | number | 32 | Tray icon size in pixels |
| `minimize_to_tray` | boolean | false | Minimize to tray |
| `close_to_tray` | boolean | false | Close to tray |

### [[tray.menu]] Entries

| Option | Type | Description |
|--------|------|-------------|
| `id` | string | Unique ID (or 'show', 'quit', 'separator') |
| `label` | string | Displayed text |

### [browser] Section

Browser mode creates a dual-WebView window (UI + Content).

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `ui_height` | number | 80 | Height of UI WebView in pixels |
| `width` | number | 1200 | Browser window width |
| `height` | number | 800 | Browser window height |

### [build] Section

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `icon_size` | number | 64 | Icon size for window icon |
| `icon_path` | string | - | Path to app icon (PNG/JPEG; use a multi-size ICO for Windows packaging) |
| `icon_background` | string | - | Background colour composited behind `icon_path` for platform app icons (for example `"#0d141a"`). Accepts `#rrggbb` or `#rrggbbaa`. Set this when the artwork is a transparent logo that needs a solid tile. |

On macOS the icon is composed into a rounded tile with standard padding, so a
transparent logo still renders as a proper app icon. The tile colour comes from
`icon_background` and is independent of the artwork in `icon_path`.

### [signing.windows] Section

| Option | Type | Description |
|--------|------|-------------|
| `certificate` | string | Path to .pfx file |
| `timestamp_url` | string | Timestamp server URL |

### [signing.macos] Section

| Option | Type | Description |
|--------|------|-------------|
| `identity` | string | Developer ID Application identity used to sign the `.app` |
| `installer_identity` | string | Developer ID Installer identity used by `productsign` for a `.pkg` |
| `entitlements` | string | Path to entitlements.plist |
| `team_id` | string | Team ID for notarization |

### [dependencies] Section

This section is retained for legacy direct-download projects. New projects should use `poly add` and JavaScript module imports so npm records dependencies in `package.json` and Vite can bundle them.

```toml
[dependencies]
chart.js = "4.4.1"
```

---

## Building Apps

Build your Poly app into a standalone executable.

### Basic Commands

```bash
# Development build
poly build demo-app

# Release build (optimized, no console window)
poly build --release demo-app

# For specific platform
poly build --release --target windows demo-app
poly build --release --target macos demo-app
poly build --release --target linux demo-app

# Build and sign
poly build --release --sign demo-app

# Create a distributable installer (a .dmg on macOS, an installer on Windows)
poly build --release --installer demo-app

# Choose the macOS installer format (.dmg default, or .pkg)
poly build --release --installer --installer-format pkg demo-app
poly build --release --installer --installer-format dmg demo-app

# Generate GitHub Actions workflow
poly build --ci demo-app
```

### Target Platforms

The default Wry runtime and CLI are built and tested on Windows x64, Linux x64, and macOS x64/ARM64. OS-specific APIs, system dependencies, and packaging behavior vary; this does not imply feature parity. NCOS native app embedding remains Windows-only. Starting with v0.5.16, GitHub Releases provide prebuilt CLI archives for Windows x64, Linux x64, and both macOS architectures; Linux users need compatible GTK and WebKitGTK runtime libraries. macOS CLI binaries are not signed or notarized.

| Target | Aliases | Description |
|--------|---------|-------------|
| `current` | - | Build for current OS (default) |
| `windows` | `win`, `win64` | Windows x64 |
| `macos` | `mac`, `darwin`, `osx` | macOS x64 app target; CLI releases include x64 and ARM64 |
| `linux` | - | Linux x64 |

> **Note:** Cross-compilation (e.g., building Windows on macOS) requires building on the target platform or using GitHub Actions.

### Build Output

```
demo-app/
└── dist/
    ├── windows/
    │   ├── demo-app.exe    # Standalone executable
    │   └── bundle/         # Bundled web assets
    │       ├── web/
    │       ├── assets/
    │       └── poly.toml
    └── Demo App.app/       # macOS: launchable app bundle
        └── Contents/
            ├── MacOS/Demo App
            ├── Info.plist
            └── Resources/
                ├── bundle/   # Bundled web assets
                └── icon.icns
```

On macOS the `.app` is the runnable artifact and is produced by every build, so
it works when double-clicked in Finder. `--installer` then adds a distributable
beside it: `demo-app-1.0.0-macos.dmg` by default, or `demo-app-1.0.0-macos.pkg`
with `--installer-format pkg`. The `.pkg` installs the app into `/Applications`;
the `.dmg` opens with the app alongside an `/Applications` shortcut.

The `.pkg` carries a `postinstall` script that runs on the machine it is
installed on. It restores the executable bit on the app's main binary and
ad-hoc signs the bundle when it is not already validly signed, so an unsigned
build still launches after installation. A Developer ID signed app passes
`codesign --verify` and is left untouched, so a real signature is never
replaced.

Every macOS build also ad-hoc signs the finished `.app`, because the linker
signs the bare binary before `Resources/` exists and that signature becomes
invalid once resources are added. Ad-hoc signing requires no certificate and no
Apple developer account, and satisfies the Apple Silicon requirement that Mach-O
binaries carry a signature. It does not make the app Gatekeeper-approved, so a
downloaded copy may still prompt.

`--sign` uses a Developer ID when one is configured, and falls back to ad-hoc
signing with a warning when it is not. Configure identities with
`[signing.macos] identity` / `installer_identity` or `POLY_MACOS_IDENTITY` /
`POLY_MACOS_INSTALLER_IDENTITY`. A `.pkg` is only signed with `productsign` when
an Installer identity is present; otherwise it stays unsigned.

If a downloaded app is blocked by Gatekeeper, the user can clear the download
quarantine flag instead of buying a certificate:

```bash
xattr -dr com.apple.quarantine "/Applications/Demo App.app"
```

### No Console Window

Built apps automatically run as GUI applications without a console window. This is achieved by:
- Building with the `gui` feature which sets the Windows subsystem to "windows"
- The executable detects the `bundle/` folder and runs as a native app

### Build Flags

| Flag | Description |
|------|-------------|
| `--release` | Optimized build, no console window |
| `--target <platform>` | Target platform (windows/macos/linux/current) |
| `--sign` | Sign executable (requires certificate) |
| `--installer` | Create installer/package |
| `--installer-format <format>` | Installer format for `--installer`; macOS accepts `dmg` (default) or `pkg` |
| `--ci` | Generate GitHub Actions workflow |

### Cross-Platform Builds with GitHub Actions

```bash
poly build --ci demo-app
```

This generates `.github/workflows/build.yml` that automatically builds for Windows, macOS, and Linux.

---

## Code Signing

Sign your executables to avoid security warnings on Windows and macOS.

### Usage

```bash
poly build --release --sign demo-app
```

### Configuration in poly.toml

```toml
[signing.windows]
certificate = "path/to/certificate.pfx"
timestamp_url = "http://timestamp.digicert.com"

[signing.macos]
identity = "Developer ID Application: Your Name (TEAMID)"
entitlements = "entitlements.plist"
team_id = "YOURTEAMID"
```

### Environment Variables

For CI/CD, use environment variables instead of storing secrets in poly.toml:

| Variable | Description |
|----------|-------------|
| `POLY_WINDOWS_CERTIFICATE` | Path to .pfx certificate file |
| `POLY_WINDOWS_CERTIFICATE_PASSWORD` | Certificate password |
| `POLY_WINDOWS_TIMESTAMP_URL` | Timestamp server URL |
| `POLY_MACOS_IDENTITY` | Signing identity |
| `POLY_MACOS_ENTITLEMENTS` | Path to entitlements.plist |
| `POLY_MACOS_APPLE_ID` | Apple ID for notarization |
| `POLY_MACOS_APP_PASSWORD` | App-specific password |
| `POLY_MACOS_TEAM_ID` | Team ID for notarization |

### Windows Requirements

- Windows SDK installed (for signtool.exe)
- Code signing certificate (.pfx file)

### macOS Requirements

- Xcode Command Line Tools
- Developer ID certificate in Keychain
- For notarization: Apple Developer account

---

## Single Instance

Prevent multiple instances of your app from running simultaneously.

### Configuration

```toml
[window]
single_instance = true
```

### Behavior

When a second instance is launched:
- It detects the existing instance via a lock file
- Exits immediately with a message
- The first instance continues running

This is useful for apps that should only have one window, like system utilities or tray apps.

---

## Dev Server Configuration

Configure the development server in `poly.toml`:

```toml
[dev]
port = 3000  # Preferred port; Poly uses a free port if this one is taken
```

`port` is a preference for development only. Poly checks whether the port is
actually free before using it, because a bind can succeed while another process
already answers on that port, and selects a free port when it is taken. Release
runs (`poly run --native --release`) and packaged apps ignore `port` and always
bind an OS-assigned port, so an installed app never competes for a fixed port
with whatever else is running. If `port = 0` or not specified, Poly uses an
OS-assigned port.

---

## Project Structure

```
my-app/
├── poly.toml        # Configuration
├── package.json     # Frontend dependencies and scripts
├── package-lock.json # Reproducible npm dependency lockfile
├── node_modules/    # Installed npm packages
├── src/
│   └── src/         # JavaScript application modules (optional)
├── web/
│   ├── index.html   # Your app
│   ├── src/
│   │   └── main.js  # JavaScript imports and frontend entry point
│   └── styles.css   # Styles
└── assets/
    └── icon.png     # App icon (for tray and taskbar)
```

---

## Package Manager

Poly uses npm's `package.json` and `package-lock.json` for JavaScript libraries. Node.js and npm must be available on `PATH`. In a plain HTML project, the first `poly add` also configures Vite and adds `web/src/main.js` as an import entry point. Existing Vite configuration is preserved.

```bash
# Add a package for normal JavaScript imports
poly add lucide

# Specific version
poly add lodash -v 4.17.21

# Remove package
poly remove lodash

# Install dependencies from package.json / package-lock.json
poly install

# Verify the installed dependency tree
poly install --verify
```

Import packages from `web/src/main.js` as usual:

```js
import { createIcons, Minus, Square, X } from 'lucide'

createIcons({ icons: { Minus, Square, X } })
```

`poly dev` starts Vite for frontend projects, and `poly build` bundles their imports for the native app. Import project assets from `web/src/main.js` with paths relative to that file, for example `import logoUrl from '../../assets/logo.svg'`. For HTML and CSS URLs, `/assets/logo.svg` serves files from the project-root `assets/` directory in Poly's native development window and packaged builds. Poly's generated Vite config proxies `/assets` to the native asset server during development. Older projects that only use `poly.lock` and `packages/` keep the direct `/packages/...` script workflow.

---

## Browser Mode

Poly provides a built-in browser mode for creating browser-like applications with a custom UI and separate content WebView. This is the recommended way to build browsers with Poly.

### Quick Start

There are two ways to enable browser mode:

**1. Using poly.toml (recommended):**

Add a `[browser]` section to your `poly.toml`:

```toml
[package]
name = "My Browser"
version = "1.0.0"

[window]
width = 1280
height = 800
decorations = false

[browser]
ui_height = 80
```

Then run:
```bash
poly run --native path/to/app
```

**2. Using --browser flag:**

```bash
poly run --native --browser path/to/app
poly run --native --browser --ui-height 100 path/to/app
```

**3. Using poly browser command (standalone):**

```bash
poly browser https://google.com --ui-html path/to/ui.html
```

### Configuration Options

**poly.toml [browser] section:**

| Option | Default | Description |
|--------|---------|-------------|
| `ui_height` | 80 | Height of UI area in pixels |

**Command line flags:**

| Flag | Default | Description |
|------|---------|-------------|
| `--browser` | false | Enable browser mode |
| `--ui-height` | 80 | Height of UI area in pixels |

### Architecture

Browser mode creates a frameless window with two WebViews:

1. **Content WebView** - Displays web pages (created first, bottom layer)
2. **UI WebView** - Your custom browser UI (created second, top layer)

```
┌─────────────────────────────────────┐
│  UI WebView (titlebar + toolbar)    │  ← ui_height (80px)
├─────────────────────────────────────┤
│                                     │
│         Content WebView             │  ← Remaining height
│         (web pages)                 │
│                                     │
└─────────────────────────────────────┘
```

> **Note:** On Windows/WebView2, the creation order matters for z-order. Browser mode handles this automatically by creating the content WebView first, then the UI WebView on top.

### UI HTML Requirements

Your `web/index.html` serves as the UI. Use `window.ipc.postMessage()` to communicate with the native layer:

**IPC Commands:**

| Command | Description |
|---------|-------------|
| `navigate:URL` | Navigate content WebView to URL |
| `minimize` | Minimize window |
| `maximize` | Toggle maximize |
| `close` | Close window |
| `drag` | Start window drag (call on mousedown) |

### Event Callbacks

The native layer calls these functions on your UI when events occur:

| Function | Parameters | Description |
|----------|------------|-------------|
| `window.onNavStart(url)` | URL string | Navigation started |
| `window.onLoadEnd(url)` | URL string | Page finished loading |
| `window.onTitleChange(title)` | Title string | Page title changed |

### Complete UI Example

```html
<!DOCTYPE html>
<html>
<head>
  <meta charset="UTF-8">
  <style>
    * { margin: 0; padding: 0; box-sizing: border-box; }
    html, body { height: 100%; overflow: hidden; }
    body { 
      font-family: 'Segoe UI', system-ui, sans-serif; 
      background: #1a1a1f; 
      color: #fff;
      display: flex;
      flex-direction: column;
    }
    
    /* Titlebar - draggable */
    .titlebar {
      height: 32px;
      background: #0f0f12;
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 0 12px;
      -webkit-app-region: drag;
    }
    
    .titlebar-title { font-size: 12px; color: #888; }
    
    /* Window controls - not draggable */
    .window-controls {
      display: flex;
      -webkit-app-region: no-drag;
    }
    
    .win-btn {
      width: 46px;
      height: 32px;
      border: none;
      background: transparent;
      color: #888;
      cursor: pointer;
    }
    .win-btn:hover { background: #333; color: #fff; }
    .win-btn.close:hover { background: #e81123; }
    
    /* Toolbar */
    .toolbar {
      height: 48px;
      background: #18181b;
      display: flex;
      align-items: center;
      padding: 0 8px;
      gap: 4px;
    }
    
    .nav-btn {
      width: 32px;
      height: 32px;
      border: none;
      background: transparent;
      color: #888;
      cursor: pointer;
      border-radius: 6px;
    }
    .nav-btn:hover { background: #333; color: #fff; }
    
    .url-input {
      flex: 1;
      height: 32px;
      background: #27272a;
      border: 1px solid #3f3f46;
      border-radius: 8px;
      padding: 0 12px;
      color: #fff;
      font-size: 13px;
    }
    .url-input:focus { border-color: #22d3ee; outline: none; }
    
    /* Loading bar */
    .loading { 
      height: 2px; 
      background: #22d3ee; 
      width: 0; 
      transition: width 0.3s; 
    }
    .loading.active { width: 100%; }
  </style>
</head>
<body>
  <div class="titlebar">
    <span class="titlebar-title" id="title">Poly Browser</span>
    <div class="window-controls">
      <button class="win-btn" onclick="window.ipc.postMessage('minimize')">─</button>
      <button class="win-btn" onclick="window.ipc.postMessage('maximize')">□</button>
      <button class="win-btn close" onclick="window.ipc.postMessage('close')">✕</button>
    </div>
  </div>
  
  <div class="toolbar">
    <button class="nav-btn" onclick="goBack()">←</button>
    <button class="nav-btn" onclick="goForward()">→</button>
    <button class="nav-btn" onclick="reload()">↻</button>
    <input type="text" class="url-input" id="url" 
           placeholder="Enter URL or search" 
           onkeydown="if(event.key==='Enter')navigate()">
    <button class="nav-btn" onclick="goHome()">🏠</button>
  </div>
  
  <div class="loading" id="loading"></div>

  <script>
    const urlInput = document.getElementById('url');
    const loading = document.getElementById('loading');
    const title = document.getElementById('title');
    let currentUrl = '';
    
    // Event callbacks from native
    window.onNavStart = function(url) {
      currentUrl = url;
      urlInput.value = url;
      loading.classList.add('active');
    };
    
    window.onLoadEnd = function(url) {
      loading.classList.remove('active');
    };
    
    window.onTitleChange = function(newTitle) {
      title.textContent = newTitle || 'Poly Browser';
    };
    
    // Navigation functions
    function navigate() {
      let url = urlInput.value.trim();
      if (!url) return;
      
      // Add https:// if missing
      if (!url.startsWith('http://') && !url.startsWith('https://')) {
        // Check if it's a search query
        if (!url.includes('.')) {
          url = 'https://google.com/search?q=' + encodeURIComponent(url);
        } else {
          url = 'https://' + url;
        }
      }
      
      urlInput.value = url;
      window.ipc.postMessage('navigate:' + url);
    }
    
    function goBack() {
      window.ipc.postMessage('navigate:javascript:history.back()');
    }
    
    function goForward() {
      window.ipc.postMessage('navigate:javascript:history.forward()');
    }
    
    function reload() {
      if (currentUrl) {
        window.ipc.postMessage('navigate:' + currentUrl);
      }
    }
    
    function goHome() {
      urlInput.value = 'https://google.com';
      navigate();
    }
  </script>
</body>
</html>
```

### Example: Minimal Browser

Create a file `browser-ui.html` with the UI above, then run:

```bash
poly browser https://google.com --ui-html browser-ui.html
```

### Tips

1. **Z-Order on Windows**: Content WebView is created first (bottom), UI WebView second (top)
2. **Dragging**: Use `-webkit-app-region: drag` on titlebar, `no-drag` on buttons
3. **Search**: Check if input contains `.` to distinguish URLs from search queries
4. **Loading State**: Use `onNavStart` to show loading, `onLoadEnd` to hide
5. **Title Updates**: `onTitleChange` fires when page title changes

---

## Browser Tab API

For building multi-tab browsers, Poly provides a dedicated Tab API that manages separate WebView instances for each tab. This is the recommended approach for browser applications.

### Configuration

Add a `[browser]` section to your `poly.toml`:

```toml
[browser]
ui_height = 80
start_url = "https://google.com"
```

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `ui_height` | number | 80 | Height of UI area in pixels |
| `start_url` | string | "https://google.com" | Initial URL for the first tab |

### IPC Commands

Send commands from your UI to the native layer using `window.ipc.postMessage()`:

| Command | Format | Description |
|---------|--------|-------------|
| Create Tab | `createTab:URL` | Creates a new tab with the given URL |
| Close Tab | `closeTab:ID` | Closes the tab with the given ID |
| Switch Tab | `switchTab:ID` | Switches to the tab with the given ID |
| Navigate | `navigate:ID:URL` | Navigates a specific tab to a URL |
| Go Back | `goBack:ID` | Goes back in history for a tab |
| Go Forward | `goForward:ID` | Goes forward in history for a tab |

```javascript
// Create a new tab
window.ipc.postMessage('createTab:https://google.com');

// Close a tab
window.ipc.postMessage('closeTab:' + tabId);

// Switch to a tab
window.ipc.postMessage('switchTab:' + tabId);

// Navigate a specific tab
window.ipc.postMessage('navigate:' + tabId + ':https://example.com');

// Navigate active tab (use 0 or omit tab ID)
window.ipc.postMessage('navigate:https://example.com');

// Go back/forward
window.ipc.postMessage('goBack:' + tabId);
window.ipc.postMessage('goForward:' + tabId);
```

### Event Callbacks

The native layer calls these functions on your UI when tab events occur:

| Function | Parameters | Description |
|----------|------------|-------------|
| `window.onTabCreated(tabId)` | Tab ID (number) | A new tab was created |
| `window.onTabActivated(tabId)` | Tab ID (number) | A tab became active |
| `window.onTabClosed(tabId)` | Tab ID (number) | A tab was closed |
| `window.onTabNavStart(tabId, url)` | Tab ID, URL | Navigation started in a tab |
| `window.onTabTitleChange(tabId, title)` | Tab ID, Title | Page title changed in a tab |
| `window.onTabLoadEnd(tabId)` | Tab ID (number) | Page finished loading in a tab |

```javascript
// Handle tab creation
window.onTabCreated = function(tabId) {
  console.log('Tab created:', tabId);
  // Add tab to your UI
};

// Handle tab activation
window.onTabActivated = function(tabId) {
  console.log('Tab activated:', tabId);
  // Update UI to show active tab
};

// Handle tab close
window.onTabClosed = function(tabId) {
  console.log('Tab closed:', tabId);
  // Remove tab from your UI
};

// Handle navigation start
window.onTabNavStart = function(tabId, url) {
  console.log('Tab', tabId, 'navigating to:', url);
  // Update URL bar, show loading indicator
};

// Handle title change (usually means page loaded)
window.onTabTitleChange = function(tabId, title) {
  console.log('Tab', tabId, 'title:', title);
  // Update tab title in UI, hide loading indicator
};

// Handle load complete
window.onTabLoadEnd = function(tabId) {
  console.log('Tab', tabId, 'loaded');
  // Hide loading indicator
};
```

### Complete Tab Browser Example

```javascript
// Tab state management
const tabs = new Map(); // tabId -> { url, title, loading }
let activeTabId = null;

// Create a new tab
function createTab(url = 'https://google.com') {
  window.ipc.postMessage('createTab:' + url);
}

// Close a tab
function closeTab(tabId) {
  if (tabs.size > 1) {
    window.ipc.postMessage('closeTab:' + tabId);
  }
}

// Switch to a tab
function switchTab(tabId) {
  if (tabId !== activeTabId) {
    window.ipc.postMessage('switchTab:' + tabId);
  }
}

// Navigate the active tab
function navigate(url) {
  if (activeTabId) {
    window.ipc.postMessage('navigate:' + activeTabId + ':' + url);
  }
}

// Event handlers
window.onTabCreated = function(tabId) {
  tabs.set(tabId, { url: 'about:blank', title: 'New Tab', loading: true });
  renderTabs();
};

window.onTabActivated = function(tabId) {
  activeTabId = tabId;
  const tab = tabs.get(tabId);
  if (tab) {
    document.getElementById('urlInput').value = tab.url;
  }
  renderTabs();
};

window.onTabClosed = function(tabId) {
  tabs.delete(tabId);
  renderTabs();
};

window.onTabNavStart = function(tabId, url) {
  const tab = tabs.get(tabId);
  if (tab) {
    tab.url = url;
    tab.loading = true;
  }
  if (tabId === activeTabId) {
    document.getElementById('urlInput').value = url;
    showLoading();
  }
  renderTabs();
};

window.onTabTitleChange = function(tabId, title) {
  const tab = tabs.get(tabId);
  if (tab) {
    tab.title = title;
    tab.loading = false;
  }
  if (tabId === activeTabId) {
    hideLoading();
  }
  renderTabs();
};

// Render tabs UI
function renderTabs() {
  const container = document.getElementById('tabs');
  container.innerHTML = Array.from(tabs.entries()).map(([id, tab]) => `
    <div class="tab ${id === activeTabId ? 'active' : ''}" onclick="switchTab(${id})">
      <span>${tab.title}</span>
      <button onclick="event.stopPropagation(); closeTab(${id})">×</button>
    </div>
  `).join('');
}

// Keyboard shortcuts
document.addEventListener('keydown', e => {
  if (e.ctrlKey && e.key === 't') {
    e.preventDefault();
    createTab();
  } else if (e.ctrlKey && e.key === 'w') {
    e.preventDefault();
    if (activeTabId) closeTab(activeTabId);
  }
});
```

### Architecture

Each tab is a separate WebView instance with its own:
- Navigation history (back/forward)
- Page state
- JavaScript context

```
┌─────────────────────────────────────┐
│  UI WebView (tabs + toolbar)        │  ← ui_height (80px)
├─────────────────────────────────────┤
│                                     │
│  Tab 1 WebView (visible)            │  ← Active tab
│                                     │
│  Tab 2 WebView (hidden)             │  ← Background tabs
│  Tab 3 WebView (hidden)             │
│                                     │
└─────────────────────────────────────┘
```

> **Note:** On Windows, the UI WebView is always on top. Tab WebViews are shown/hidden based on which tab is active.

---

*Documentation for Poly v0.3.0*


---

## WebView API

The WebView API allows creating and managing multiple WebViews within a window. This is the core API for building browser-like applications with Poly.

> **Note:** On Windows/WebView2, newly created WebViews appear on top of existing ones. Create content WebViews first, then UI WebViews.

### Creating WebViews

#### `poly.webview.create(id, options)`

Creates a new WebView within the current window.

**Parameters:**
| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `id` | string | required | Unique identifier for the WebView |
| `url` | string | "about:blank" | Initial URL to load |
| `html` | string | - | HTML content (alternative to url) |
| `x` | number | 0 | X position in pixels |
| `y` | number | 0 | Y position in pixels |
| `width` | number | 800 | Width in pixels |
| `height` | number | 600 | Height in pixels |
| `visible` | boolean | true | Whether WebView is visible |
| `transparent` | boolean | false | Transparent background |
| `devtools` | boolean | false | Enable DevTools |
| `userAgent` | string | - | Custom user agent string |
| `zoomLevel` | number | 1.0 | Initial zoom level (1.0 = 100%) |
| `autoplay` | boolean | true | Allow media autoplay |

**Returns:** `Promise<{success: boolean, id: string} | {error: string}>`

```javascript
// Create a content WebView
const result = await poly.webview.create('content', {
  url: 'https://example.com',
  x: 0,
  y: 80,
  width: 1200,
  height: 720,
  devtools: true
});
```

#### `poly.webview.destroy(id)`

Removes a WebView.

```javascript
await poly.webview.destroy('content');
```

### Navigation

#### `poly.webview.navigate(id, url)`

Navigates a WebView to a URL.

```javascript
await poly.webview.navigate('content', 'https://google.com');
```

#### `poly.webview.loadHtml(id, html)`

Loads HTML content directly into a WebView.

```javascript
await poly.webview.loadHtml('content', '<h1>Hello World</h1>');
```

#### `poly.webview.goBack(id)`

Navigates back in history.

```javascript
await poly.webview.goBack('content');
```

#### `poly.webview.goForward(id)`

Navigates forward in history.

```javascript
await poly.webview.goForward('content');
```

#### `poly.webview.reload(id)`

Reloads the current page.

```javascript
await poly.webview.reload('content');
```

#### `poly.webview.stop(id)`

Stops loading the current page.

```javascript
await poly.webview.stop('content');
```

### Display & Layout

#### `poly.webview.setBounds(id, bounds)`

Sets the position and size of a WebView.

```javascript
await poly.webview.setBounds('content', {
  x: 0,
  y: 80,
  width: 1200,
  height: 720
});
```

#### `poly.webview.getBounds(id)`

Gets the current bounds of a WebView.

```javascript
const bounds = await poly.webview.getBounds('content');
// {x: 0, y: 80, width: 1200, height: 720}
```

#### `poly.webview.setVisible(id, visible)`

Shows or hides a WebView.

```javascript
await poly.webview.setVisible('content', false);
```

#### `poly.webview.focus(id)`

Focuses a WebView.

```javascript
await poly.webview.focus('content');
```

#### `poly.webview.setZoom(id, level)`

Sets the zoom level (1.0 = 100%).

```javascript
await poly.webview.setZoom('content', 1.5); // 150% zoom
```

#### `poly.webview.setMainBounds(bounds)`

Resizes the main app WebView.

```javascript
await poly.webview.setMainBounds({ x: 0, y: 0, width: 1200, height: 80 });
```

### Content Execution

#### `poly.webview.eval(id, script)`

Executes JavaScript in a WebView.

```javascript
await poly.webview.eval('content', 'document.title');
```

### State & Information

#### `poly.webview.get(id)`

Gets information about a specific WebView.

**Returns:**
```javascript
{
  id: string,
  url: string,
  title: string,
  visible: boolean,
  isLoading: boolean,
  canGoBack: boolean,
  canGoForward: boolean,
  zoomLevel: number,
  bounds: { x, y, width, height }
}
```

```javascript
const info = await poly.webview.get('content');
if (info.canGoBack) {
  // Show back button
}
```

#### `poly.webview.list()`

Lists all WebViews with their state.

```javascript
const webviews = await poly.webview.list();
```

### Events

WebViews emit events for navigation, title changes, loading state, and more. Use `pollEvents()` to retrieve pending events, or use the convenience event listeners.

#### `poly.webview.pollEvents()`

Retrieves all pending events from WebViews.

**Event Types:**
| Type | Data | Description |
|------|------|-------------|
| `navigate` | `{id, url}` | Navigation started |
| `navigateFinish` | `{id, url}` | Navigation completed |
| `titleChange` | `{id, title}` | Page title changed |
| `loadStart` | `{id}` | Page started loading |
| `loadFinish` | `{id}` | Page finished loading |
| `newWindow` | `{id, url, target}` | New window requested (target="_blank") |
| `download` | `{id, url, filename}` | Download requested |
| `close` | `{id}` | WebView was closed |
| `historyChange` | `{id, canGoBack, canGoForward}` | History state changed |
| `permission` | `{id, permission, origin}` | Permission requested |

```javascript
// Poll for events
const { events } = await poly.webview.pollEvents();
for (const event of events) {
  switch (event.type) {
    case 'titleChange':
      document.title = event.title;
      break;
    case 'newWindow':
      // Handle new window request
      await poly.webview.navigate('content', event.url);
      break;
  }
}
```

#### Event Listeners (Convenience API)

```javascript
// Listen for navigation
poly.webview.onNavigate('content', (url) => {
  console.log('Navigated to:', url);
});

// Listen for title changes
poly.webview.onTitleChange('content', (title) => {
  document.title = title;
});

// Listen for loading state
poly.webview.onLoadStart('content', () => {
  showSpinner();
});

poly.webview.onLoadFinish('content', () => {
  hideSpinner();
});

// Listen for new window requests
poly.webview.onNewWindow('content', (url, target) => {
  // Open in same WebView or create new one
  poly.webview.navigate('content', url);
});

// Listen for downloads
poly.webview.onDownload('content', (url, filename) => {
  console.log('Download:', filename);
});

// Listen for history changes
poly.webview.onHistoryChange('content', ({ canGoBack, canGoForward }) => {
  backButton.disabled = !canGoBack;
  forwardButton.disabled = !canGoForward;
});

// Listen to all WebViews (wildcard)
poly.webview.on('titleChange', '*', (id, title) => {
  console.log(`WebView ${id} title: ${title}`);
});
```

### Permissions

#### `poly.webview.respondToPermission(id, permission, granted)`

This API shape is reserved for permission prompts, but the current native WebView backend does not implement permission responses. Calls return an unsupported-operation error; do not rely on this API to grant or deny camera, microphone, or geolocation access.

No runnable example is provided because the backend does not currently emit permission requests or apply responses.

### Complete Browser Example

```javascript
// Initialize browser UI
async function initBrowser() {
  // Create content WebView (bottom layer)
  await poly.webview.create('content', {
    url: 'https://example.com',
    x: 0, y: 80,
    width: window.innerWidth,
    height: window.innerHeight - 80,
    devtools: true
  });
  
  // Set up event listeners
  poly.webview.onTitleChange('content', (title) => {
    document.getElementById('title').textContent = title;
  });
  
  poly.webview.onNavigate('content', (url) => {
    document.getElementById('url-bar').value = url;
  });
  
  poly.webview.onHistoryChange('content', ({ canGoBack, canGoForward }) => {
    document.getElementById('back-btn').disabled = !canGoBack;
    document.getElementById('forward-btn').disabled = !canGoForward;
  });
  
  poly.webview.onNewWindow('content', (url) => {
    // Open links in same WebView
    poly.webview.navigate('content', url);
  });
  
  poly.webview.onLoadStart('content', () => {
    document.getElementById('loading').style.display = 'block';
  });
  
  poly.webview.onLoadFinish('content', () => {
    document.getElementById('loading').style.display = 'none';
  });
}

// Navigation functions
async function navigate() {
  let url = document.getElementById('url-bar').value;
  if (!url.startsWith('http')) url = 'https://' + url;
  await poly.webview.navigate('content', url);
}

async function goBack() {
  await poly.webview.goBack('content');
}

async function goForward() {
  await poly.webview.goForward('content');
}

async function reload() {
  await poly.webview.reload('content');
}

// Handle window resize
window.addEventListener('resize', async () => {
  await poly.webview.setBounds('content', {
    x: 0, y: 80,
    width: window.innerWidth,
    height: window.innerHeight - 80
  });
});

initBrowser();
```

---

## CEF API

`poly.cef.*` controls Poly-managed CEF browser surfaces. Build with `--features cef`; bundle the matching CEF runtime before distributing the app. The JavaScript bridge is present in the runtime, but CEF calls are unavailable unless the binary was built and initialized with CEF. See the separate [CEF setup guide](../poly/docs/CEF.md) for build and packaging details.

```javascript
if (await poly.cef.available()) {
  await poly.cef.create('docs', 'https://example.com', 900, 650, {
    x: 0,
    y: 40,
    width: 900,
    height: 610,
  });
  await poly.cef.navigate('docs', 'https://example.com/help');
}
```

| Method | Purpose |
|---|---|
| `available()` | Check whether CEF initialized successfully. |
| `create(id, url, width?, height?, bounds?)` | Create a managed browser surface. |
| `navigate(id, url)`, `goBack(id)`, `goForward(id)`, `reload(id)` | Navigate browser history. |
| `resize(id, width, height)`, `setBounds(id, bounds)`, `setVisible(id, visible)` | Update surface geometry and visibility. |
| `mouseMove`, `mouseButton`, `mouseWheel`, `key` | Forward input to the surface. |
| `favicon(id)`, `metadata(id)` | Read browser metadata. |
| `readFrame(id, since?)` | Read a changed RGBA frame for windowless rendering; returns `null` when no new frame is ready. |
| `destroy(id)` | Release a managed surface. |

CEF currently has platform-specific rendering paths and is not a drop-in guarantee of identical behavior across Windows, macOS, and Linux. Review the setup guide's renderer and sandbox limitations before shipping.

## MultiView API

Create windows with multiple WebViews. Perfect for building browser-like applications, split-pane editors, or any UI that needs multiple independent web content areas.

### Overview

The MultiView API creates a new window with multiple WebViews arranged in a layout. Each WebView can:
- Display different content (URL or HTML)
- Communicate with other views via messages
- Be resized and repositioned dynamically

**Important:** Views are stacked in creation order. The first view in the array is at the bottom, the last is on top. For browser UIs, put the content view first and the UI view last.

### `poly.multiview.create(options)`

Creates a new multi-view window.

**Parameters:**

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `title` | string | "Poly MultiView" | Window title |
| `width` | number | 1024 | Window width |
| `height` | number | 768 | Window height |
| `decorations` | boolean | false | Show native titlebar |
| `resizable` | boolean | true | Allow resizing |
| `icon` | string | - | Path to window icon |
| `views` | array | [] | Array of view configurations |

**View Configuration:**

| Property | Type | Default | Description |
|----------|------|---------|-------------|
| `id` | string | "view" | Unique identifier for the view |
| `url` | string | "about:blank" | URL to load |
| `html` | string | - | HTML content (alternative to url) |
| `x` | number | 0 | X position in window |
| `y` | number | 0 | Y position in window |
| `width` | number | 800 | View width |
| `height` | number | 600 | View height |
| `transparent` | boolean | false | Transparent background |
| `devtools` | boolean | false | Enable DevTools |

**Returns:** `Promise<{id: number}>` - Window ID

```javascript
// Create a browser-like window
const win = await poly.multiview.create({
  title: 'My Browser',
  width: 1200,
  height: 800,
  decorations: false,
  views: [
    // Content view (bottom layer)
    { 
      id: 'content', 
      url: 'https://example.com',
      x: 0, y: 80, 
      width: 1200, height: 720 
    },
    // UI view (top layer)
    { 
      id: 'ui', 
      url: 'http://localhost:3000/browser-ui.html',
      x: 0, y: 0, 
      width: 1200, height: 80,
      transparent: true
    }
  ]
});

console.log('Window created with ID:', win.id);
```

### `poly.multiview.navigate(windowId, viewId, url)`

Navigates a specific view to a URL.

**Parameters:**

| Parameter | Type | Description |
|-----------|------|-------------|
| `windowId` | number | Window ID from create() |
| `viewId` | string | View ID to navigate |
| `url` | string | URL to load |

```javascript
// Navigate content view to a new URL
await poly.multiview.navigate(win.id, 'content', 'https://google.com');
```

### `poly.multiview.postMessage(windowId, viewId, message)`

Sends a message to a view. The view receives it as a `polymessage` event.

**Parameters:**

| Parameter | Type | Description |
|-----------|------|-------------|
| `windowId` | number | Window ID |
| `viewId` | string | Target view ID |
| `message` | any | Message data (will be JSON stringified) |

```javascript
// Send message from backend to UI view
await poly.multiview.postMessage(win.id, 'ui', {
  type: 'urlChanged',
  url: 'https://google.com'
});
```

**Receiving messages in a view:**

```javascript
window.addEventListener('polymessage', (e) => {
  const data = e.detail;
  console.log('Received:', data);
  
  if (data.type === 'urlChanged') {
    document.getElementById('url-bar').value = data.url;
  }
});
```

### `poly.multiview.setBounds(windowId, viewId, bounds)`

Changes the position and size of a view.

**Parameters:**

| Parameter | Type | Description |
|-----------|------|-------------|
| `windowId` | number | Window ID |
| `viewId` | string | View ID |
| `bounds` | object | `{x, y, width, height}` |

```javascript
// Resize content view
await poly.multiview.setBounds(win.id, 'content', {
  x: 0,
  y: 100,
  width: 1200,
  height: 700
});
```

### `poly.multiview.close(windowId)`

Closes a multi-view window.

```javascript
await poly.multiview.close(win.id);
```

### `poly.multiview.list()`

Lists all multi-view windows.

**Returns:** `Promise<{windows: Array<{id, title, views}>}>`

```javascript
const result = await poly.multiview.list();
console.log('Open windows:', result.windows);
```

### `poly.multiview.get(windowId)`

Gets information about a specific window.

**Returns:** `Promise<{id, title, views} | {error: string}>`

```javascript
const info = await poly.multiview.get(win.id);
console.log('Window title:', info.title);
console.log('Views:', info.views);
```

### IPC Between Views

Views can communicate with each other using `window.ipc.postMessage()`:

```javascript
// In UI view - navigate content view
function navigateTo(url) {
  window.ipc.postMessage(`navigate:content:${url}`);
}

// Usage
navigateTo('https://google.com');
```

**IPC Commands:**

| Command | Format | Description |
|---------|--------|-------------|
| Navigate | `navigate:viewId:url` | Navigate a view to URL |
| Minimize | `minimize` | Minimize window |
| Maximize | `maximize` | Toggle maximize |
| Close | `close` | Close window |
| Drag | `drag` | Start window drag |

### Complete Browser Example

**poly.toml:**
```toml
[package]
name = "My Browser"
version = "1.0.0"

[window]
width = 1200
height = 800
decorations = false
```

**main.js (app entry):**
```javascript
// Create browser window on startup
async function init() {
  const win = await poly.multiview.create({
    title: 'My Browser',
    width: 1200,
    height: 800,
    icon: 'assets/icon.png',
    views: [
      // Content area (bottom)
      { 
        id: 'content', 
        url: 'https://example.com',
        x: 0, y: 80, 
        width: 1200, height: 720 
      },
      // Browser UI (top)
      { 
        id: 'ui', 
        url: 'http://localhost:3000/ui.html',
        x: 0, y: 0, 
        width: 1200, height: 80 
      }
    ]
  });
}

init();
```

**ui.html (browser UI):**
```html
<!DOCTYPE html>
<html>
<head>
  <style>
    * { margin: 0; padding: 0; box-sizing: border-box; }
    body { 
      background: #1a1a1f; 
      color: #fff; 
      font-family: system-ui;
      height: 80px;
    }
    .toolbar {
      display: flex;
      align-items: center;
      height: 100%;
      padding: 0 12px;
      gap: 8px;
    }
    .url-bar {
      flex: 1;
      height: 36px;
      background: #2a2a35;
      border: none;
      border-radius: 8px;
      padding: 0 12px;
      color: #fff;
    }
    .btn {
      width: 36px;
      height: 36px;
      background: transparent;
      border: none;
      color: #888;
      cursor: pointer;
      border-radius: 6px;
    }
    .btn:hover { background: rgba(255,255,255,0.1); color: #fff; }
  </style>
</head>
<body>
  <div class="toolbar" data-poly-window-drag>
    <button class="btn" onclick="goBack()">←</button>
    <button class="btn" onclick="goForward()">→</button>
    <button class="btn" onclick="refresh()">↻</button>
    <input type="text" class="url-bar" id="url" 
           placeholder="Enter URL..." 
           onkeydown="if(event.key==='Enter')navigate()">
    <button class="btn" onclick="navigate()">Go</button>
    <div style="width:20px"></div>
    <button class="btn" data-poly-window-action="minimize">─</button>
    <button class="btn" data-poly-window-action="maximize">□</button>
    <button class="btn" data-poly-window-action="close">✕</button>
  </div>

  <script>
    function navigate() {
      let url = document.getElementById('url').value;
      if (!url.startsWith('http')) url = 'https://' + url;
      window.ipc.postMessage('navigate:content:' + url);
    }
    
    function goBack() {
      // Would need history tracking
    }
    
    function goForward() {
      // Would need history tracking
    }
    
    function refresh() {
      const url = document.getElementById('url').value;
      if (url) window.ipc.postMessage('navigate:content:' + url);
    }
  </script>
  <script type="module">
    import { getCurrentWindow } from './src/poly.js';
    const appWindow = getCurrentWindow();
    document.querySelectorAll('[data-poly-window-action]').forEach(button => {
      button.addEventListener('click', () => appWindow[button.dataset.polyWindowAction]());
    });
    document.querySelectorAll('[data-poly-window-drag]').forEach(titlebar => {
      titlebar.addEventListener('mousedown', event => {
        if (event.button === 0 && !event.target.closest('button')) appWindow.startDragging();
      });
    });
  </script>
</body>
</html>
```

---

## Known Issues

### Multi-WebView Z-Order (Windows)

WebViews created via `poly.webview.create()` always appear on top of existing WebViews. There is no way to control the stacking order. This is a limitation of the underlying WebView2 component on Windows.

**Impact:** For browser apps, create content WebView first, then UI WebView.

**Status:** Waiting for upstream fix in wry/WebView2.

### Window Shadow Pulsing (Windows)

On Windows with DWM composition, frameless windows may show pulsing shadows. This is a known WebView2/Windows issue.

**Workaround:** Use `decorations = true` (native titlebar) or accept the visual artifact.
