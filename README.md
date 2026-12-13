# NeoKit Hub

A native launcher for the NeoKit creative suite: **NeoCut** (video), **NeoImage** (photos), **Scatter** (boards, a native app) and **NeoTool** (screen recorder, palette maker, file converter and font editor). Install an app once, and it runs on this computer with no internet connection. It also appears in your system's app menu like any other program.

- **Native hub.** The launcher is written in Rust with [GPUI](https://www.gpui.rs), Zed's GPU-accelerated UI framework. It starts fast and needs no web engine.
- **Real apps.** Each installed app runs in its own window and process (`neokit-runtime`) on a built-in Chromium engine ([Electron](https://www.electronjs.org), including the H.264 and AAC codecs that camera and screen recordings use). Apps behave the same on every system and don't depend on WebKitGTK or other system web engines.
- **Private.** Each app keeps its projects in its own profile on this computer. Nothing is uploaded.

The previous Tauri version is kept in [`old-tauri/`](old-tauri/) for reference.

## Layout

| Path | What it is |
| --- | --- |
| `crates/hub` | `neokit`: the hub window. Installs, updates, removes and opens apps. `neokit --open <id>` starts an app without the hub (the system menu entries run this). |
| `crates/runtime` | `neokit-runtime`: runs one installed app. It serves the app's files and starts the bundled Electron with `crates/runtime/electron/main.js` (one file, no dependencies). `--app=<id>`; `--url=http://localhost:3000` points it at a dev server; flags after `--` go to Chromium. |
| `crates/core` | Shared code: the app registry, settings, pack install/serve, system menu entries. |
| `apps.json` | The app registry. The hub, the runtime and the menu entries all read from it. |
| `assets/` | Logos, icons and the Inter font, built into the hub. |
| `scripts/build-packs.mjs` | Builds the installable app packs from each app's repo (see below). |
| `third_party/xattr` | A one-line fix to a GPUI dependency that doesn't build with current `libc` on Linux. |

## Building

You only need Rust:

```sh
cargo build                 # hub + runtime; the first build downloads Electron (~110 MB, checksum-verified, cached in target/electron-cache/)
cargo run -p neokit-hub     # open the hub
```

The runtime's build script puts Electron in `target/<profile>/electron/`, with `main.js` as its app. A release is that folder: `neokit`, `neokit-runtime` and `electron/`, shipped together. To build offline, set `NEOKIT_ELECTRON_ZIP` to a downloaded `electron-v<version>-<platform>.zip`. The pinned version is `ELECTRON_VERSION` in `crates/runtime/build.rs`.

### Runtime requirements on Linux

Electron needs the libraries any Chromium-based browser needs (NSS, GTK 3, ALSA, CUPS client, libdrm, libgbm, libxkbcommon, X11 libraries). Desktop installs almost always have them already, and they don't include WebKitGTK. The hub needs Vulkan (`libvulkan.so.1`), which every desktop with a working GPU driver has.

Chromium's renderer sandbox needs unprivileged user namespaces (or a setuid-root `chrome-sandbox`, which only a system package can install). On systems that block them, such as Ubuntu 24.04+, the runtime starts Electron with `--no-sandbox` instead of failing. The windows only run NeoKit's own app code.


## Releases

To release a version, put the version in the commit message on `main`, e.g. `git commit -m "v1.2.0: NeoTool shortcuts"`. The **Release** workflow (`.github/workflows/release.yml`) then:

- builds a Windows x64 installer, a macOS arm64 DMG and a Linux x86_64 AppImage;
- stamps the version into the app;
- publishes a GitHub release tagged `v1.2.0`.

A version with a suffix, like `v1.2.0-beta.1`, becomes a pre-release. Commits without a version build nothing. You can also run the workflow by hand from the Actions tab. The packaging files are in `packaging/`.

## App packs

Installing an app downloads a **pack**: a static build of the app, listed in a manifest (`manifest.json`). The official list is published by the **Offline packs** workflow (`.github/workflows/packs.yml`) to this repo's `packs` release. The workflow runs nightly and deletes packs older than 4 days that the list no longer uses.

To build packs yourself:

```sh
npm install
node scripts/build-packs.mjs          # all apps → packs-dist/
```

Then point the hub at your list. Set `"packsManifestUrl"` in the settings file (`~/.config/neokit/settings.json` on Linux) to the full path of `packs-dist/manifest.json`, or run the hub with `NEOKIT_PACKS_MANIFEST=/path/to/packs-dist/manifest.json`.

## Native apps (Scatter)

Scatter is a native Rust program ([Scatter-rs](https://github.com/arc360alt/Scatter-rs)), not a pack. Its `apps.json` entry has a `native` section: the repository, plus the release file and the program inside it for each system. Scatter has builds for Linux x86_64, Windows x64 and macOS arm64. The hub:

1. Gets the repository's latest GitHub release.
2. Downloads this system's file (`.tar.gz` or `.zip`) and checks it against the SHA-256 digest GitHub publishes.
3. Unpacks it to `apps/scatter/` and starts the program directly, without the NeoKit runtime.

A new release shows up as an update, like a new pack. Scatter keeps its boards in its own data folder (`~/.local/share/scatter` on Linux), so removing it from the hub never touches them.

To try a real install:

```sh
cargo test -p neokit-core --features net --test native -- --ignored
```

## Where things live (Linux)

| What | Where |
| --- | --- |
| Installed apps | `~/.local/share/neokit/apps/<id>/` |
| App data (projects, settings) | `~/.local/share/neokit/profiles/<id>/` |
| Hub settings | `~/.config/neokit/settings.json` |
| Menu entries | `~/.local/share/applications/neokit-<id>.desktop` |

Removing an app keeps its projects. Delete its profile folder to remove those too.

## Desktop extras

Beyond running the website's code, the runtime adds what a desktop app needs:

- **Shortcuts into an app.** An app's `shortcuts` in `apps.json` (NeoTool's four tools) appear as buttons on its hub card and as right-click actions on its launcher entry (`neokit --open neotool --path /record`).
- **Screen recording.** `getDisplayMedia` gets a native "choose what to share" window with screen and window thumbnails. On Wayland, the desktop portal's own picker is used.
- **Offline everything.** Packs bundle what the websites load from CDNs (such as NeoTool's ffmpeg.wasm core).

## Adding an app

1. Add an entry to `apps.json`, and its single-colour SVG logo to `assets/logos/<id>.svg` (also list it in `crates/hub/src/assets.rs`).
2. Teach `scripts/build-packs.mjs` how to build it. For a native program, give it a `native` section instead (see Scatter's).
3. Rebuild. The app appears in the hub.

## Platform status

- **Linux**: primary target.
- **Windows / macOS**: the code has paths for them (menu entries are Start-menu `.cmd` launchers and `~/Applications/NeoKit/*.app` bundles), but it hasn't been built or tested there yet.

MIT licensed. Inter is under the SIL Open Font License (`assets/fonts/Inter-LICENSE.txt`).