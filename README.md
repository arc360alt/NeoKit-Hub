# NeoKit Hub

The desktop home for [NeoKit](https://github.com/arc360alt/NeoKit). One small app that opens **NeoCut**, **NeoImage** and **Scatter** as real desktop apps, each in its own native window. Think Creative Cloud, but free, open source and about **4.5 MB**.

- **Small**: built with [Tauri](https://tauri.app), so it uses the system web engine (WebKit on macOS and Linux, WebView2 on Windows) instead of bundling Chromium.
- **Works offline**: install any app (or all three, about 30 MB to download) and it runs from your computer, so you can edit on a plane. Installed apps update themselves in the background when you're online.
- **Or stream it**: apps you haven't installed load from their official sites.
- **Feels native**: no marketing pages. NeoCut and NeoImage open straight on their project lists, Scatter opens on its board. Native menus, shortcuts (⌘1–⌘3), windows that remember their size and position, downloads saved to `~/Downloads` with a "Show in Finder" toast.
- **Private**: projects stay in each app's on-device storage, kept per app and persistent across launches.

## Getting started

Prerequisites: [Node.js](https://nodejs.org) 20+ and [Rust](https://rustup.rs). On Linux, also install the [Tauri system dependencies](https://tauri.app/start/prerequisites/#linux).

```bash
npm install
npm run app:dev     # run the hub with hot reload
npm run app:build   # build a release (.app + .dmg on macOS, .msi/.exe on Windows, .deb/.AppImage/.rpm on Linux)
```

Release output goes to `src-tauri/target/release/bundle/`.

Other scripts:

```bash
npm run dev                       # the hub UI alone in a browser (reads the registry directly)
npm run icons                     # regenerate every app icon from src-tauri/icons/source.svg
cd src-tauri && cargo test        # registry and launcher tests
```

## Offline use

Each app can be installed as an **offline pack**: a static build of the app that the hub downloads, checks against its SHA-256 and serves from disk through its own URL scheme (`neocut://localhost`, `neoimage://localhost`, `scatter://localhost`; `http://neocut.localhost` etc. on Windows). These are secure contexts, so file storage (OPFS), IndexedDB and WebCodecs all work, and nothing is fetched from the internet to run the editors.

| App | Download | On disk |
| --- | --- | --- |
| NeoCut | 17 MB | 60 MB |
| NeoImage | 7 MB | 26 MB |
| Scatter | 6 MB | 15 MB |

Which copy a window loads, in order: a custom source from Settings, then the installed offline pack, then the official website.

**Good to know**
- An installed app keeps its own projects, separate from the website version (browsers keep storage per site).
- These features still need the internet: stock photos, videos and sounds, sending feedback, Scatter cloud sync, and downloading AI models the first time (background removal, captions, Scatter's assistant). Once a model is downloaded it's cached and works offline. NeoImage's extra Google Fonts are also fetched the first time you use them.

### Building and publishing packs

```bash
npm run packs                                  # build all three into packs-dist/
npm run packs -- neocut                        # just one
npm run packs -- --source neocut=../NeoCut     # from a local checkout
```

The script clones each app's repo into `.packs-build/` and applies a few desktop-only changes to that copy (the repos themselves are never touched):
- Next.js `output: "export"` instead of a server.
- Marketing pages and server API routes removed.
- The editor route pre-rendered once and served for every project id.
- Analytics and bot protection dropped.
- Scatter's Google Fonts bundled.

It writes `<app>-<version>.zip` files plus `manifest.json`.

The hub reads the pack list from `packsManifest` in `src-tauri/apps.json`, by default the `packs` release of this repo. The included GitHub Actions workflow (`.github/workflows/packs.yml`) builds and publishes it nightly or on demand. To test a pack list before publishing, set **Settings → Offline → App downloads** to a local path such as `/path/to/packs-dist/manifest.json`, or launch the hub with `NEOKIT_PACKS_MANIFEST=...`.

**Adding offline support for a new app**: add a build entry to `APPS` in `scripts/build-packs.mjs`. If the app has dynamic routes, add `offlineFallbacks` for them in `apps.json`.

## How it works

```
NeoKit Hub (Tauri)
├── Hub window       React + Tailwind UI in src/          lists apps, settings, about
└── App windows      one native window per app            loads https://cut.neokit.org/projects etc.
     └── desktop shell (src-tauri/inject/desktop-shell.js) injected before the page's own scripts
```

The app windows are driven by a single registry, **`src-tauri/apps.json`**. The hub UI, the File menu, the ⌘-number shortcuts and the per-window rules all come from it.

| Field | What it does |
| --- | --- |
| `origin` | Where the app is served from. |
| `startPath` | The first page opened. `/projects` skips NeoCut's and NeoImage's landing pages. |
| `homePaths` | The website's landing page(s). Links to them are hidden, and navigations to them (links, `router.push`, typed URLs) go to `startPath`. |
| `webOnlyPaths` | Pages such as `/blog` or `/changelog` that open in the system browser instead of the app window. |
| `hideSelectors` | Extra CSS selectors to hide in the desktop version. |
| `window` | Default and minimum size. Minimum widths stay above the apps' "use a bigger screen" breakpoints. |
| `background` | Window colour while loading, so there's no white flash. |

Links to other websites, `target="_blank"` and `window.open` open in the default browser.

### Adding a new NeoKit app

1. Add an entry to `src-tauri/apps.json`.
2. Add its logo (a white, 32×32 SVG) to `public/logos/products/`.
3. Rebuild. The app appears in the hub, in Quick launch and in the File menu with the next ⌘-number.

### App sources (self-hosting and local development)

In **Settings → App sources** you can point any app at another server, for example a self-hosted copy or `http://localhost:3000` while working on NeoCut itself. Leave the field empty to use the official site. Settings are saved to the platform config directory (`~/Library/Application Support/org.neokit.hub/settings.json` on macOS).

## Project layout

```
src/                       hub UI (React 19, Tailwind 4, NeoKit design tokens, Inter, Hugeicons)
  pages/                   Apps, Settings, About
  components/              sidebar, app cards, UI primitives
  lib/hub.ts               typed bridge to the Rust commands
public/logos/              NeoKit and product logos
scripts/build-packs.mjs    builds the offline packs
src-tauri/
  apps.json                the app registry
  inject/desktop-shell.js  makes web apps behave like desktop apps
  src/launcher.rs          opens app windows: navigation rules, downloads, zoom
  src/packs.rs             offline packs: install, update, verify, serve from disk
  src/menu.rs              native menu bar, generated from the registry
  src/commands.rs          commands for the hub UI and the desktop shell
  src/registry.rs          registry loading and path rules
  src/settings.rs          persisted settings
  capabilities/hub.json    what the hub window may call
```

App windows load remote pages, so they get no permissions by default. Each window receives a runtime capability for one command, `shell_bridge`, scoped to that window and the app's own origin. It can only open http(s)/mailto links in the browser and reveal files downloaded in the current session.

## Platform notes

- **macOS** (primary target): uses WKWebView. WebGPU (Scatter's local AI assistant) needs macOS 26 or later. Closing the hub hides it; click the Dock icon or press ⌘0 to bring it back.
- **Windows**: uses WebView2 (Chromium), which is preinstalled on Windows 10 and 11. Everything is supported.
- **Linux**: uses WebKitGTK. The editors work, but WebKitGTK has no WebGPU yet, so Scatter's AI assistant is unavailable.
- Release builds aren't code-signed yet. On macOS, right-click → Open the first time, or sign with your Developer ID (`APPLE_SIGNING_IDENTITY`; see the Tauri docs).

## License

MIT
