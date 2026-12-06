import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { fillPlatform } from "./platform";

export type AppInfo = {
	id: string;
	name: string;
	kind: string;
	tagline: string;
	description: string;
	logo: string;
	badge: "blue" | "amber";
	repo: string;
	origin: string;
	effectiveOrigin: string;
	/** Where windows load from: the installed offline copy, the website, or a custom URL. */
	source: "offline" | "web" | "custom";
	startPath: string;
	running: boolean;
};

export type RemotePack = {
	version: string;
	appVersion: string;
	commit: string;
	url: string;
	sha256: string;
	size: number;
	unpackedSize: number;
};

export type PackStatus = {
	id: string;
	installed: { version: string; appVersion: string; commit: string; builtAt: string } | null;
	available: RemotePack | null;
	updateAvailable: boolean;
	busy: boolean;
	diskSize: number;
};

export type PackProgress = {
	id: string;
	phase: "downloading" | "verifying" | "installing" | "done" | "error";
	received: number;
	total: number;
	message: string | null;
};

export type Settings = {
	theme: "system" | "light" | "dark";
	hideHubOnLaunch: boolean;
	originOverrides: Record<string, string>;
	autoUpdatePacks: boolean;
	packsManifestUrl: string;
};

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

import registry from "../../src-tauri/apps.json";

/** Outside the desktop shell (plain `npm run dev` in a browser) the registry is read directly. */
const browserApps = (): AppInfo[] =>
	(registry.apps as Omit<AppInfo, "effectiveOrigin" | "running" | "source">[]).map((a) => ({
		...a,
		effectiveOrigin: a.origin,
		source: "web" as const,
		running: false,
	}));

let browserSettings: Settings = {
	theme: "system",
	hideHubOnLaunch: false,
	originOverrides: {},
	autoUpdatePacks: true,
	packsManifestUrl: "",
};

export const hub = {
	listApps: () =>
		(inTauri ? invoke<AppInfo[]>("list_apps") : Promise.resolve(browserApps())).then((apps) =>
			apps.map((a) => ({ ...a, tagline: fillPlatform(a.tagline), description: fillPlatform(a.description) })),
		),
	openApp: (id: string, newWindow = false) =>
		inTauri
			? invoke<string>("open_app", { id, newWindow })
			: (() => {
					const a = browserApps().find((x) => x.id === id);
					if (a) window.open(a.origin + a.startPath, "_blank");
					return Promise.resolve(id);
				})(),
	openInBrowser: (id: string) =>
		inTauri ? invoke<void>("open_in_browser", { id }) : hub.openApp(id).then(() => {}),
	openExternal: (url: string) =>
		inTauri ? invoke<void>("open_external", { url }) : Promise.resolve(void window.open(url, "_blank")),
	getSettings: () => (inTauri ? invoke<Settings>("get_settings") : Promise.resolve(browserSettings)),
	setSettings: (settings: Settings) =>
		inTauri
			? invoke<Settings>("set_settings", { settings })
			: Promise.resolve((browserSettings = settings)),
	onAppsChanged: (cb: () => void): Promise<UnlistenFn> =>
		inTauri ? listen("apps-changed", cb) : Promise.resolve(() => {}),
	packStatus: () => (inTauri ? invoke<PackStatus[]>("pack_status") : Promise.resolve([])),
	/** Fetches the pack list; resolves to [statuses, error-if-the-list-couldn't-be-fetched]. */
	checkPacks: () =>
		inTauri
			? invoke<[PackStatus[], string | null]>("check_packs")
			: Promise.resolve([[], "Offline copies need the desktop app."] as [PackStatus[], string | null]),
	installPack: (id: string) => invoke("install_pack", { id }),
	uninstallPack: (id: string) => invoke<void>("uninstall_pack", { id }),
	onPackProgress: (cb: (p: PackProgress) => void): Promise<UnlistenFn> =>
		inTauri ? listen<PackProgress>("pack-progress", (e) => cb(e.payload)) : Promise.resolve(() => {}),
	/** Runs a menu action (keyboard shortcuts on Windows/Linux, which have no menu bar). */
	menuAction: (action: string) => (inTauri ? invoke<void>("menu_action", { action }) : Promise.resolve()),
	onNavigate: (cb: (page: string) => void): Promise<UnlistenFn> =>
		inTauri ? listen<string>("navigate", (e) => cb(e.payload)) : Promise.resolve(() => {}),
};

export type Reachability = "checking" | "online" | "offline";

/** Whether an app's server answers. Uses an opaque request, so CORS doesn't matter. */
export async function checkReachable(origin: string, timeoutMs = 6000): Promise<boolean> {
	const controller = new AbortController();
	const timer = setTimeout(() => controller.abort(), timeoutMs);
	try {
		await fetch(origin, { mode: "no-cors", cache: "no-store", signal: controller.signal });
		return true;
	} catch {
		return false;
	} finally {
		clearTimeout(timer);
	}
}

export function hostOf(origin: string) {
	try {
		return new URL(origin).host;
	} catch {
		return origin;
	}
}

export function applyTheme(theme: Settings["theme"]) {
	const dark =
		theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
	document.documentElement.classList.toggle("dark", dark);
}

export function formatBytes(bytes: number) {
	if (bytes < 1e6) return `${Math.max(1, Math.round(bytes / 1e3))} KB`;
	if (bytes < 1e9) return `${(bytes / 1e6).toFixed(bytes < 1e7 ? 1 : 0)} MB`;
	return `${(bytes / 1e9).toFixed(1)} GB`;
}
