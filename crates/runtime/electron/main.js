// NeoKit runtime, Electron side. Started by `neokit-runtime` (Rust), which
// passes the app's settings in NEOKIT_CONFIG and serves the app's files.
// This file only manages windows: no dependencies, no npm project.
//
//   - the app runs at https://<id>.localhost/ (its requests go to the Rust file server)
//   - links to other sites and the website-only pages open in the system browser
//   - window.open of the app's own pages opens another app window
//   - downloads go straight to the Downloads folder
//   - screen recording (getDisplayMedia) gets a native "choose what to share" picker
//   - F5/Ctrl+R reload, Ctrl +/-/0 zoom, F11 full screen, F12 developer tools
"use strict";

const { app, BrowserWindow, Menu, desktopCapturer, net, screen, session, shell } = require("electron");
const fs = require("node:fs");
const path = require("node:path");

const cfg = (() => {
	try {
		return JSON.parse(process.env.NEOKIT_CONFIG || "");
	} catch {
		return null;
	}
})();

if (!cfg) {
	console.error("NeoKit apps are started with: neokit-runtime --app=<id>");
	app.exit(2);
} else {
	run();
}

function run() {
	app.setName(cfg.name);
	app.setPath("userData", cfg.profileDir);
	if (process.platform === "linux") {
		// Groups the windows under the app's own launcher entry and icon.
		app.commandLine.appendSwitch("class", cfg.wmClass);
		app.setDesktopName(`${cfg.wmClass}.desktop`);
		// The apps keep no passwords; don't ask for the system keyring.
		app.commandLine.appendSwitch("password-store", "basic");
	}
	if (process.platform === "win32") app.setAppUserModelId(`org.neokit.${cfg.id}`);
	// No menu bar inside the windows (macOS keeps its standard menu, which
	// carries copy/paste there).
	if (process.platform !== "darwin") Menu.setApplicationMenu(null);

	// One process per app: starting it again opens another window.
	// The second launch passes its start page (e.g. a NeoTool tool) along.
	if (!app.requestSingleInstanceLock({ url: cfg.startUrl })) {
		app.quit();
		return;
	}
	app.on("second-instance", (_event, _argv, _cwd, data) => {
		openWindow(data && originOf(data.url) === cfg.origin ? data.url : cfg.startUrl);
	});
	app.on("window-all-closed", () => app.quit());
	app.on("activate", () => BrowserWindow.getAllWindows().length === 0 && openWindow(cfg.startUrl));

	app.whenReady().then(() => {
		if (cfg.serverUrl) serveApp();
		session.defaultSession.on("will-download", (_event, item) => {
			item.setSavePath(uniqueDownloadPath(item.getFilename()));
		});
		session.defaultSession.setDisplayMediaRequestHandler(chooseCaptureSource);
		openWindow(cfg.startUrl);
	});
}

/** Answers https://<id>.localhost from the Rust file server; other https requests pass through. */
function serveApp() {
	session.defaultSession.protocol.handle("https", (request) => {
		const url = new URL(request.url);
		if (url.host !== cfg.host) return net.fetch(request, { bypassCustomProtocolHandlers: true });
		const headers = { "x-neokit-token": cfg.token };
		const range = request.headers.get("range");
		if (range) headers.range = range;
		return net.fetch(cfg.serverUrl + url.pathname + url.search, { headers, bypassCustomProtocolHandlers: true });
	});
}

const norm = (p) => (p.length > 1 ? p.replace(/\/+$/, "") : p);
const isHome = (p) => norm(p) !== norm(cfg.startPath) && cfg.homePaths.some((h) => norm(h) === norm(p));
const isWebOnly = (p) =>
	cfg.webOnlyPaths.some((w) => norm(p) === norm(w) || norm(p).startsWith(norm(w) + "/"));

function originOf(url) {
	try {
		const u = new URL(url);
		return `${u.protocol}//${u.host}`;
	} catch {
		return "";
	}
}

function openExternal(url) {
	if (/^(https?|mailto|tel):/i.test(url)) shell.openExternal(url).catch(() => {});
}

function openWindow(url) {
	const area = screen.getPrimaryDisplay().workAreaSize;
	const w = cfg.window;
	const width = Math.round(Math.max(Math.min(w.width, area.width * 0.94), Math.min(w.minWidth, area.width)));
	const height = Math.round(Math.max(Math.min(w.height, area.height * 0.92), Math.min(w.minHeight, area.height)));
	const win = new BrowserWindow({
		width,
		height,
		minWidth: Math.min(w.minWidth, area.width),
		minHeight: Math.min(w.minHeight, area.height),
		title: cfg.name,
		backgroundColor: cfg.background,
		autoHideMenuBar: true,
		show: false,
		webPreferences: { contextIsolation: true, sandbox: true, spellcheck: true },
	});
	win.once("ready-to-show", () => win.show());

	const contents = win.webContents;
	contents.setWindowOpenHandler(({ url: target }) => {
		if (originOf(target) === cfg.origin) openWindow(target);
		else openExternal(target);
		return { action: "deny" };
	});
	contents.on("will-navigate", (event, target) => {
		if (/^(mailto|tel):/i.test(target)) {
			event.preventDefault();
			openExternal(target);
			return;
		}
		if (!/^https?:/i.test(target)) return;
		if (originOf(target) !== cfg.origin) {
			// Other sites open in the browser, not inside the app.
			event.preventDefault();
			openExternal(target);
			return;
		}
		const p = new URL(target).pathname;
		if (isHome(p)) {
			// The website's landing page: go straight to the app instead.
			event.preventDefault();
			contents.loadURL(cfg.startUrl);
		} else if (isWebOnly(p)) {
			// Blog, changelog...: only on the website.
			event.preventDefault();
			openExternal(cfg.webOrigin + p);
		}
	});
	contents.on("before-input-event", (event, input) => {
		if (input.type !== "keyDown") return;
		const mod = process.platform === "darwin" ? input.meta : input.control;
		const key = input.key.toLowerCase();
		let handled = true;
		if (key === "f5" || (mod && !input.shift && key === "r")) contents.reload();
		else if (mod && (key === "=" || key === "+")) contents.setZoomLevel(contents.getZoomLevel() + 0.5);
		else if (mod && key === "-") contents.setZoomLevel(contents.getZoomLevel() - 0.5);
		else if (mod && !input.shift && key === "0") contents.setZoomLevel(0);
		else if (key === "f11") win.setFullScreen(!win.isFullScreen());
		else if (key === "f12" || (mod && input.shift && key === "i")) contents.toggleDevTools();
		else handled = false;
		if (handled) event.preventDefault();
	});
	contents.on("render-process-gone", (_event, details) => {
		if (details.reason !== "clean-exit") contents.reload();
	});

	win.loadURL(url);
	return win;
}

/** `~/Downloads/name.ext`, or `name (2).ext` if that exists. */
function uniqueDownloadPath(filename) {
	const name = path.basename(filename || "download") || "download";
	const ext = path.extname(name);
	const stem = name.slice(0, name.length - ext.length) || name;
	let candidate = path.join(cfg.downloadsDir, name);
	for (let n = 2; fs.existsSync(candidate); n++) candidate = path.join(cfg.downloadsDir, `${stem} (${n})${ext}`);
	return candidate;
}

/**
 * getDisplayMedia: lets the user choose a screen or window. Electron has no
 * picker of its own. On Wayland the desktop portal already asked and returns
 * the one chosen source, so it is used directly.
 */
async function chooseCaptureSource(request, callback) {
	let sources;
	try {
		sources = await desktopCapturer.getSources({ types: ["screen", "window"], thumbnailSize: { width: 320, height: 180 } });
	} catch (error) {
		console.error("neokit: can't list screens and windows:", error);
		callback({});
		return;
	}
	const chosen = sources.length === 1 ? sources[0] : await pickSource(sources);
	if (!chosen) {
		callback({});
		return;
	}
	// System audio can only be captured this way on Windows.
	const audio = request.audioRequested && process.platform === "win32" ? "loopback" : undefined;
	callback(audio ? { video: chosen, audio } : { video: chosen });
}

const escapeHtml = (text) =>
	String(text).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

/** Shows a small window with every screen and window; resolves to the chosen one, or null. */
function pickSource(sources) {
	return new Promise((resolve) => {
		const parent = BrowserWindow.getFocusedWindow() ?? undefined;
		const picker = new BrowserWindow({
			parent,
			modal: !!parent,
			width: 780,
			height: 560,
			minWidth: 480,
			minHeight: 360,
			title: "Choose what to share",
			backgroundColor: "#0d0d0d",
			autoHideMenuBar: true,
			show: false,
			webPreferences: { contextIsolation: true, sandbox: true },
		});
		let done = false;
		const finish = (source) => {
			if (done) return;
			done = true;
			resolve(source);
			if (!picker.isDestroyed()) picker.close();
		};
		// Choices arrive as navigations to neokit-pick:<index> (no preload script needed).
		picker.webContents.on("will-navigate", (event, url) => {
			event.preventDefault();
			const index = Number(url.replace(/^neokit-pick:/, ""));
			finish(Number.isInteger(index) ? (sources[index] ?? null) : null);
		});
		picker.on("closed", () => finish(null));
		picker.once("ready-to-show", () => picker.show());

		const card = (source, index) => `
			<button onclick="location.href='neokit-pick:${index}'">
				<img src="${source.thumbnail.isEmpty() ? "" : source.thumbnail.toDataURL()}" alt="">
				<span>${escapeHtml(source.name)}</span>
			</button>`;
		const group = (title, items) =>
			items.length ? `<h2>${title}</h2><div class="grid">${items.map(([s, i]) => card(s, i)).join("")}</div>` : "";
		const indexed = sources.map((s, i) => [s, i]);
		const html = `<!doctype html><html><head><meta charset="utf-8"><title>Choose what to share</title><style>
			:root { color-scheme: dark; font: 13px system-ui, sans-serif; }
			body { margin: 0; padding: 20px 24px 72px; background: #0d0d0d; color: #ddd; }
			h1 { font-size: 18px; margin: 0 0 4px; } p { color: #8c8c8c; margin: 0 0 8px; }
			h2 { font-size: 12px; text-transform: uppercase; letter-spacing: .04em; color: #8c8c8c; margin: 20px 0 10px; }
			.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 12px; }
			button { all: unset; cursor: pointer; display: flex; flex-direction: column; gap: 8px; padding: 8px; border-radius: 10px; border: 1px solid #292929; background: #121212; }
			button:hover, button:focus-visible { border-color: #1ea7f0; background: #0b1d29; }
			img { width: 100%; aspect-ratio: 16 / 9; object-fit: contain; background: #000; border-radius: 6px; }
			span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
			footer { position: fixed; left: 0; right: 0; bottom: 0; padding: 14px 24px; background: #0d0d0d; border-top: 1px solid #292929; text-align: right; }
			footer button { display: inline-block; padding: 8px 14px; flex-direction: row; }
		</style></head><body>
			<h1>Choose what to share</h1>
			<p>${escapeHtml(cfg.name)} will record the screen or window you pick.</p>
			${group("Entire screen", indexed.filter(([s]) => s.id.startsWith("screen:")))}
			${group("Window", indexed.filter(([s]) => !s.id.startsWith("screen:")))}
			<footer><button onclick="location.href='neokit-pick:cancel'">Cancel</button></footer>
			<script>addEventListener("keydown", (e) => e.key === "Escape" && (location.href = "neokit-pick:cancel"));</script>
		</body></html>`;
		picker.loadURL(`data:text/html;charset=utf-8,${encodeURIComponent(html)}`);
	});
}
