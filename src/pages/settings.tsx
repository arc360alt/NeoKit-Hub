import { HugeiconsIcon } from "@hugeicons/react";
import { ComputerIcon, Moon02Icon, RefreshIcon, Sun03Icon, Tick02Icon } from "@hugeicons/core-free-icons";
import { useEffect, useState, type ReactNode } from "react";
import { formatBytes, hub, hostOf, type AppInfo, type Settings } from "../lib/hub";
import { useOffline } from "../lib/offline";
import { AppLogo } from "../components/app-card";
import { Button, Segmented, Switch } from "../components/ui";
import { isMac, shortcut } from "../lib/platform";

export function SettingsPage({
	apps,
	settings,
	onSaved,
	onError,
}: {
	apps: AppInfo[];
	settings: Settings;
	onSaved: (settings: Settings) => void;
	onError: (message: string) => void;
}) {
	const save = async (next: Settings) => {
		try {
			onSaved(await hub.setSettings(next));
			return true;
		} catch (e) {
			onError(String(e));
			return false;
		}
	};

	return (
		<div className="mx-auto flex w-full max-w-3xl flex-col gap-8 px-10 pt-2 pb-12">
			<header className="animate-fade-up flex flex-col gap-1.5">
				<h1 className="text-3xl font-bold tracking-tight">Settings</h1>
				<p className="text-muted-foreground text-base">How NeoKit Hub looks and opens your apps.</p>
			</header>

			<Section title="General">
				<Row label="Theme" hint="The hub's appearance. Each app has its own theme switch too.">
					<Segmented
						value={settings.theme}
						onChange={(theme) => save({ ...settings, theme })}
						options={[
							{ value: "system", label: "System", icon: <HugeiconsIcon icon={ComputerIcon} size={14} /> },
							{ value: "light", label: "Light", icon: <HugeiconsIcon icon={Sun03Icon} size={14} /> },
							{ value: "dark", label: "Dark", icon: <HugeiconsIcon icon={Moon02Icon} size={14} /> },
						]}
					/>
				</Row>
				<Row
					label="Hide the hub after opening an app"
					hint={
						isMac
							? `Bring it back from the Dock or with ${shortcut("0")}.`
							: `Bring it back with ${shortcut("0")} in any app window. Closing the last app quits the hub.`
					}
				>
					<Switch
						label="Hide the hub after opening an app"
						checked={settings.hideHubOnLaunch}
						onChange={(hideHubOnLaunch) => save({ ...settings, hideHubOnLaunch })}
					/>
				</Row>
			</Section>

			<OfflineSection apps={apps} settings={settings} save={save} />

			<Section
				title="App sources"
				description="Where each app is loaded from. Leave a field empty to use the offline copy if it's installed, otherwise the official site. Use this for a self-hosted copy, or http://localhost:3000 while you work on an app. Applies to windows opened afterwards."
			>
				{apps.map((app) => (
					<SourceRow key={app.id} app={app} settings={settings} save={save} />
				))}
			</Section>
		</div>
	);
}

function SourceRow({
	app,
	settings,
	save,
}: {
	app: AppInfo;
	settings: Settings;
	save: (s: Settings) => Promise<boolean>;
}) {
	const stored = settings.originOverrides[app.id] ?? "";
	const [value, setValue] = useState(stored);
	const [saved, setSaved] = useState(false);
	useEffect(() => setValue(stored), [stored]);
	const dirty = value.trim() !== stored;

	const commit = async (next: string) => {
		const overrides = { ...settings.originOverrides, [app.id]: next.trim() };
		if (await save({ ...settings, originOverrides: overrides })) {
			setSaved(true);
			setTimeout(() => setSaved(false), 1500);
		}
	};

	return (
		<div className="flex items-center gap-4 px-5 py-4">
			<AppLogo app={app} size="sm" />
			<div className="flex min-w-0 flex-1 flex-col gap-1.5">
				<span className="text-sm font-medium">{app.name}</span>
				<form
					className="flex items-center gap-2"
					onSubmit={(e) => {
						e.preventDefault();
						commit(value);
					}}
				>
					<input
						value={value}
						onChange={(e) => setValue(e.target.value)}
						placeholder={app.origin}
						spellCheck={false}
						autoCorrect="off"
						autoCapitalize="off"
						aria-label={`${app.name} source`}
						className="bg-input focus:ring-primary/40 h-8 flex-1 rounded-md border px-3 font-mono text-[0.78rem] outline-none focus:ring-2"
					/>
					{dirty ? (
						<Button type="submit" size="sm" variant="default">
							Save
						</Button>
					) : stored ? (
						<Button size="sm" variant="ghost" onClick={() => commit("")}>
							Reset
						</Button>
					) : saved ? (
						<span className="text-constructive inline-flex items-center gap-1 px-2 text-sm">
							<HugeiconsIcon icon={Tick02Icon} size={14} /> Saved
						</span>
					) : (
						<span className="text-muted-foreground px-2 text-xs">Official</span>
					)}
				</form>
				{stored && (
					<span className="text-muted-foreground text-xs">
						Opens {hostOf(stored)}
						{app.startPath !== "/" && app.startPath}
					</span>
				)}
			</div>
		</div>
	);
}

function Section({ title, description, children }: { title: string; description?: string; children: ReactNode }) {
	return (
		<section className="animate-fade-up flex flex-col gap-3">
			<div className="flex flex-col gap-1">
				<h2 className="text-base font-semibold">{title}</h2>
				{description && <p className="text-muted-foreground text-sm leading-relaxed">{description}</p>}
			</div>
			<div className="bg-card/70 divide-y rounded-xl border">{children}</div>
		</section>
	);
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
	return (
		<div className="flex items-center justify-between gap-6 px-5 py-4">
			<div className="flex flex-col gap-0.5">
				<span className="text-sm font-medium">{label}</span>
				{hint && <span className="text-muted-foreground text-xs">{hint}</span>}
			</div>
			{children}
		</div>
	);
}

function OfflineSection({
	apps,
	settings,
	save,
}: {
	apps: AppInfo[];
	settings: Settings;
	save: (s: Settings) => Promise<boolean>;
}) {
	const offline = useOffline();
	const [manifest, setManifest] = useState(settings.packsManifestUrl);
	useEffect(() => setManifest(settings.packsManifestUrl), [settings.packsManifestUrl]);

	return (
		<Section
			title="Offline"
			description="Installed apps run from this computer, so you can edit with no internet connection. Projects in an installed app are kept separately from the website version of that app."
		>
			{apps.map((app) => {
				const pack = offline.packs[app.id];
				const progress = offline.progress[app.id];
				const detail = progress
					? "Installing…"
					: pack?.installed
						? `Installed · ${formatBytes(pack.diskSize)} · version ${pack.installed.version}${pack.updateAvailable ? " · update available" : ""}`
						: pack?.available
							? `Not installed · ${formatBytes(pack.available.size)} download`
							: "Not installed";
				return (
					<div key={app.id} className="flex items-center gap-4 px-5 py-3.5">
						<AppLogo app={app} size="sm" />
						<div className="flex min-w-0 flex-1 flex-col">
							<span className="text-sm font-medium">{app.name}</span>
							<span className="text-muted-foreground truncate text-xs">{detail}</span>
						</div>
						{pack?.installed ? (
							<div className="flex gap-2">
								{pack.updateAvailable && (
									<Button size="sm" variant="secondary" disabled={!!progress} onClick={() => offline.install(app.id)}>
										Update
									</Button>
								)}
								<Button
									size="sm"
									variant="ghost"
									disabled={!!progress || app.running}
									title={app.running ? `Close ${app.name} first` : undefined}
									onClick={() => offline.uninstall(app.id)}
								>
									Remove
								</Button>
							</div>
						) : (
							<Button
								size="sm"
								variant="outline"
								disabled={!pack?.available || !!progress}
								onClick={() => offline.install(app.id)}
							>
								Install
							</Button>
						)}
					</div>
				);
			})}
			<Row label="Update offline apps automatically" hint="Downloads new versions in the background when you're online.">
				<Switch
					label="Update offline apps automatically"
					checked={settings.autoUpdatePacks}
					onChange={(autoUpdatePacks) => save({ ...settings, autoUpdatePacks })}
				/>
			</Row>
			<div className="flex flex-col gap-2 px-5 py-4">
				<div className="flex items-center justify-between gap-4">
					<div className="flex flex-col gap-0.5">
						<span className="text-sm font-medium">App downloads</span>
						<span className="text-muted-foreground text-xs">
							{offline.listError
								? `Couldn't check for offline versions: ${offline.listError}`
								: "Offline versions are up to date with the latest list."}
						</span>
					</div>
					<Button size="sm" variant="outline" disabled={offline.checking} onClick={() => offline.check()}>
						<HugeiconsIcon icon={RefreshIcon} size={14} className={offline.checking ? "animate-spin" : ""} />
						Check now
					</Button>
				</div>
				<form
					className="flex items-center gap-2"
					onSubmit={async (e) => {
						e.preventDefault();
						if (await save({ ...settings, packsManifestUrl: manifest.trim() })) offline.check();
					}}
				>
					<input
						value={manifest}
						onChange={(e) => setManifest(e.target.value)}
						placeholder="Official NeoKit downloads"
						spellCheck={false}
						aria-label="Offline pack list"
						className="bg-input focus:ring-primary/40 h-8 flex-1 rounded-md border px-3 font-mono text-[0.78rem] outline-none focus:ring-2"
					/>
					{manifest.trim() !== settings.packsManifestUrl && (
						<Button type="submit" size="sm">
							Save
						</Button>
					)}
				</form>
				<span className="text-muted-foreground text-xs">
					Advanced: a pack list URL or file path (manifest.json from scripts/build-packs.mjs). Leave empty for the
					official one.
				</span>
			</div>
		</Section>
	);
}
