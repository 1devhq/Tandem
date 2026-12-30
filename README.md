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

## Linux preview downloads

The [GitHub Releases](https://github.com/1devhq/Tandem/releases) page is where tested x86_64 Linux preview packages will appear once the release workflow succeeds. Download the AppImage for a portable build or the DEB for Debian/Ubuntu. Check the supplied SHA256SUMS.txt before running a package.

On Linux, mark an AppImage executable with `chmod +x Tandem*.AppImage`, then launch it. AppImage may require FUSE compatibility libraries.

## Windows preview\n\nWindows 10/11 x64 builds are produced by [Tandem build](https://github.com/1devhq/Tandem/actions/workflows/build.yml). Open a successful run and download the `tandem-windows-latest` artifact, extract the ZIP, and run the NSIS installer. These are experimental unsigned builds; verify the run and source before installing. Direct API chat is supported; native CLI and terminal capabilities remain disabled pending Windows-specific process isolation and cancellation.\n\nTo build locally in PowerShell (Node.js 22+, Rust MSVC, Microsoft C++ Build Tools and WebView2 required):\n\n```powershell\nnpm ci\nnpm run check\nnpm test\ncargo test --locked --manifest-path src-tauri/Cargo.toml --lib\nnpm run tauri build -- --bundles nsis\n```\n\nThe installer is generated under `src-tauri/target/release/bundle/nsis/`.\n\n## Build on Linux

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

GitHub Actions builds Linux first-class packages, plus macOS and experimental Windows packages. Initial CI results are needed before claiming these builds are verified. The Rust lockfile includes the new HTTP dependencies and is checked in for reproducible builds.

Do not commit API credentials, local databases, or build output.
