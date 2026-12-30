# Tandem

A desktop workspace for working with multiple AI assistants side by side. Built with Rust, Tauri, Svelte, and SQLite.

Tandem combines chat, agent terminals, handoffs, project tools, and a visual workspace. Use installed Codex, Antigravity, Claude, and Ollama CLIs, or configure a direct API provider.

## Platform status

| Platform | Status |
| --- | --- |
| Linux | Primary target. Native Unix CLI/PTY, Git workspace tools, Chrome discovery, desktop integrations, DEB and AppImage packaging. Build verification pending. |
| macOS | Original target. Existing native functionality retained; regression build pending. |
| Windows | Experimental desktop/API-chat target. CLI terminals, native CLI execution, scoped inspection, tool bridge, command runner and desktop capture are intentionally disabled until secure Windows equivalents are implemented. Build verification pending. |

Linux screenshot capture uses Spectacle or gnome-screenshot. X11 window anchors require wmctrl; Wayland uses manual anchors rather than bypassing compositor restrictions.

## Downloads and release formats

The [GitHub Releases](https://github.com/1devhq/Tandem/releases) page hosts cross-platform alpha builds after the native build/test matrix succeeds. The previous Linux-only alpha remains available.

| Platform | Stationary (setup/install) | Portable (local TandemData folder) |
| --- | --- | --- |
| Linux x86_64 | DEB installer, AppImage setup, native setup executable | Extract-only DEB, AppImage, native executable |
| macOS Apple Silicon | Silicon stationary DMG | Silicon portable DMG |
| macOS Intel | Intel stationary DMG | Intel portable DMG |
| Windows x86_64 | NSIS setup EXE | Standalone EXE |

Each stationary macOS DMG contains an Apple Installer PKG, a native setup launcher, Tandem.app, and an Applications shortcut. Open the PKG or run tandem-setup to install. Each portable DMG contains the portable app bundle and bare executable; **copy these to a writable folder before launching**, rather than running from the read-only disk image.

### Linux

Install the stationary DEB with your package manager. The stationary AppImage and bare native setup executable ask for confirmation, then install Tandem for your user and create an application-menu shortcut. No root access is required. For AppImages and executables, set the executable permission using `chmod +x <filename>`. The generic executable requires system Tauri/WebKitGTK libraries; AppImage may need FUSE compatibility libraries. Portable variants run directly and do not install.

To use the portable DEB without installing it:

```sh
dpkg-deb -x Tandem-linux-x86_64-portable.deb ./TandemPortable
./TandemPortable/opt/tandem-portable/tandem-portable
```

### Portable mode

A file or app bundle named `-portable` (or ` Portable.app` on macOS), or launched with the `--portable` flag, uses a sibling `TandemData` directory for the SQLite database, backups and isolated browser profile. Keep this directory with the portable application. On Linux and Windows the main webview's storage is also placed there; on macOS the portable webview uses a temporary session, so preferences held only in localStorage do not persist. External AI CLI installations and authentication are not bundled or relocated.

Portable builds do not remove the need for compatible OS runtime libraries. Windows requires WebView2; native Windows CLI and terminal capabilities are still disabled. These are experimental unsigned/unnotarized builds. Verify `SHA256SUMS.txt` before installing.

### Publishing

The [cross-platform release workflow](https://github.com/1devhq/Tandem/actions/workflows/release.yml) runs native tests and packaging for Linux x86_64, Apple Silicon, Intel macOS and Windows x86_64. Run it manually on main with a new alpha tag for subsequent releases. It publishes only once all 12 expected assets and their checksums are present.

## Build on Linux

Install Node.js 22+, npm, a current stable Rust toolchain, and the Tauri 2 system prerequisites.

Arch / CachyOS:

```sh
sudo pacman -S --needed base-devel webkit2gtk-4.1 libayatana-appindicator librsvg libxdo openssl
npm ci
npm run tauri dev
```

Ubuntu 24.04:

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev
npm ci
npm run tauri dev
```

For production packages: `npm run tauri build -- --bundles deb,appimage`.

On macOS install Xcode command-line tools. On Windows use the MSVC Rust toolchain, Microsoft C++ Build Tools and WebView2. Then run `npm ci` and `npm run tauri dev`.

## Direct API chat

Configure credentials and model IDs in the environment **before starting Tandem**. No API keys are stored in the database, frontend, or repository. The app takes credentials out of its environment at startup to prevent its child tools from inheriting them. Choose a configured provider in Chats and keep project access set to chat-only.

| Provider | Credential | Model |
| --- | --- | --- |
| OpenAI | `OPENAI_API_KEY` | `TANDEM_OPENAI_MODEL` |
| Anthropic | `ANTHROPIC_API_KEY` | `TANDEM_ANTHROPIC_MODEL` |
| Gemini | `GEMINI_API_KEY` | `TANDEM_GEMINI_MODEL` |
| OpenAI-compatible | `TANDEM_COMPATIBLE_API_KEY` | `TANDEM_COMPATIBLE_MODEL` |

For the compatible API also set `TANDEM_COMPATIBLE_BASE_URL` to the API base, including its version prefix (e.g. `http://127.0.0.1:11434/v1` for a locally running compatible server). HTTP is restricted to loopback; remote endpoints require HTTPS. A loopback endpoint may omit its key.

API chat is text-only in this first implementation, uses the existing external-provider confirmation, and does not provide CLI tools, browser access, or native session resumption. Responses are buffered rather than streamed; cancellation discards the result but may wait for the bounded request timeout. Compatible API requests are treated as external even when running on loopback. Restart Tandem after updating the configuration.

## Development

```sh
npm ci
npm run check
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

GitHub Actions builds and tests Linux, macOS and experimental Windows packages. Check the release workflow for platform verification status. The Rust lockfile includes the new HTTP dependencies and is checked in for reproducible builds.

Do not commit API credentials, local databases, or build output.
