import { useCallback, useEffect, useState } from "react";
import { applyTheme, checkReachable, hub, type AppInfo, type Reachability, type Settings } from "./lib/hub";
import { Sidebar, type Page } from "./components/sidebar";
import { AppsPage } from "./pages/apps";
import { SettingsPage } from "./pages/settings";
import { AboutPage } from "./pages/about";
import { cn } from "./lib/cn";
import { OfflineProvider } from "./lib/offline";
import { isMac } from "./lib/platform";
import { useMenuShortcuts } from "./lib/shortcuts";

const DEFAULT_SETTINGS: Settings = {
	theme: "system",
	hideHubOnLaunch: false,
	originOverrides: {},
	autoUpdatePacks: true,
	packsManifestUrl: "",
};

export default function App() {
	const [page, setPage] = useState<Page>("apps");
	const [apps, setApps] = useState<AppInfo[]>([]);
	const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
	const [reach, setReach] = useState<Record<string, Reachability>>({});
	const [error, setError] = useState<string | null>(null);

	useMenuShortcuts((e) => setError(String(e)));

	const refresh = useCallback(() => hub.listApps().then(setApps).catch((e) => setError(String(e))), []);

	const recheck = useCallback((list: AppInfo[]) => {
		setReach(Object.fromEntries(list.map((a) => [a.id, "checking" as const])));
		for (const app of list) {
			if (app.source === "offline") {
				setReach((r) => ({ ...r, [app.id]: "online" }));
				continue;
			}
			checkReachable(app.effectiveOrigin).then((ok) =>
				setReach((r) => ({ ...r, [app.id]: ok ? "online" : "offline" })),
			);
		}
	}, []);

	useEffect(() => {
		refresh();
		hub.getSettings().then(setSettings).catch(() => {});
		const unlisten = [
			hub.onAppsChanged(refresh),
			hub.onNavigate((p) => (p === "settings" || p === "about" || p === "apps") && setPage(p)),
		];
		return () => unlisten.forEach((u) => u.then((f) => f()));
	}, [refresh]);

	// Re-check reachability when the set of sources changes.
	const sourcesKey = apps.map((a) => a.effectiveOrigin).join("|");
	useEffect(() => {
		if (apps.length) recheck(apps);
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [sourcesKey, recheck]);

	useEffect(() => {
		applyTheme(settings.theme);
		if (settings.theme !== "system") return;
		const mq = matchMedia("(prefers-color-scheme: dark)");
		const onChange = () => applyTheme("system");
		mq.addEventListener("change", onChange);
		return () => mq.removeEventListener("change", onChange);
	}, [settings.theme]);

	useEffect(() => {
		if (!error) return;
		const t = setTimeout(() => setError(null), 6000);
		return () => clearTimeout(t);
	}, [error]);

	return (
		<OfflineProvider onChanged={refresh} onError={setError}>
		<div className="flex h-full">
			<Sidebar page={page} onPage={setPage} apps={apps} onError={setError} />
			<main className="relative flex min-w-0 flex-1 flex-col">
				<div data-tauri-drag-region className={cn("shrink-0", isMac ? "h-[52px]" : "h-6")} />
				<div className="scrollbar-thin flex-1 overflow-y-auto" key={page}>
					{page === "apps" && (
						<AppsPage apps={apps} reach={reach} onRecheck={() => recheck(apps)} onError={setError} />
					)}
					{page === "settings" && (
						<SettingsPage apps={apps} settings={settings} onSaved={setSettings} onError={setError} />
					)}
					{page === "about" && <AboutPage apps={apps} />}
				</div>
				<div
					role="alert"
					className={cn(
						"bg-background pointer-events-none absolute bottom-6 left-1/2 max-w-[80%] -translate-x-1/2 rounded-lg border px-4 py-2.5 text-sm shadow-xl transition-all",
						error ? "translate-y-0 opacity-100" : "translate-y-2 opacity-0",
					)}
				>
					<span className="text-destructive font-medium">Something went wrong: </span>
					{error}
				</div>
			</main>
		</div>
		</OfflineProvider>
	);
}
