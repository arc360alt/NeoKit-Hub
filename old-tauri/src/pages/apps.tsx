import { HugeiconsIcon } from "@hugeicons/react";
import { AirplaneModeIcon, Download04Icon, HardDriveIcon, LockIcon, RefreshIcon } from "@hugeicons/core-free-icons";
import { formatBytes, type AppInfo, type Reachability } from "../lib/hub";
import { useOffline } from "../lib/offline";
import { AppCard } from "../components/app-card";
import { Button } from "../components/ui";

function greeting() {
	const h = new Date().getHours();
	if (h < 5) return "Working late";
	if (h < 12) return "Good morning";
	if (h < 18) return "Good afternoon";
	return "Good evening";
}

export function AppsPage({
	apps,
	reach,
	onRecheck,
	onError,
}: {
	apps: AppInfo[];
	reach: Record<string, Reachability>;
	onRecheck: () => void;
	onError: (message: string) => void;
}) {
	const running = apps.filter((a) => a.running).length;
	// Only apps that load from the web need a connection.
	const anyOffline = apps.some((a) => a.source !== "offline" && reach[a.id] === "offline");

	return (
		<div className="mx-auto flex w-full max-w-6xl flex-col gap-8 px-10 pt-2 pb-12">
			<header className="animate-fade-up flex items-end justify-between gap-6">
				<div className="flex flex-col gap-1.5">
					<h1 className="text-3xl font-bold tracking-tight">{greeting()}</h1>
					<p className="text-muted-foreground text-base">
						{running > 0
							? `${running} ${running === 1 ? "app is" : "apps are"} open. Pick up where you left off.`
							: "Pick an app to start creating. Everything is free, forever."}
					</p>
				</div>
				{anyOffline && (
					<Button variant="outline" size="sm" onClick={onRecheck}>
						<HugeiconsIcon icon={RefreshIcon} size={14} />
						Check again
					</Button>
				)}
			</header>

			<OfflineBanner apps={apps} />

			<section aria-label="Apps" className="grid grid-cols-1 gap-5 md:grid-cols-2 lg:grid-cols-3">
				{apps.map((app, i) => (
					<AppCard key={app.id} app={app} reach={reach[app.id] ?? "checking"} index={i} onError={onError} />
				))}
			</section>

			{anyOffline && (
				<p className="text-caution -mt-3 text-sm">
					Some apps couldn't be reached. Apps without an offline copy load from the web, so check your
					connection, or install them for offline use while you're online.
				</p>
			)}

			<section className="grid grid-cols-1 gap-5 md:grid-cols-2">
				<Fact
					icon={<HugeiconsIcon icon={LockIcon} size={20} strokeWidth={1.7} />}
					title="Your work stays on this computer"
					body="Projects, photos and boards are saved on your device by each app. Nothing is uploaded unless you turn on sync yourself."
				/>
				<Fact
					icon={<HugeiconsIcon icon={HardDriveIcon} size={20} strokeWidth={1.7} />}
					title="Megabytes, not gigabytes"
					body="The hub uses your system's built-in web engine. Installing every app for offline use takes well under 100 MB, and updates download in the background."
				/>
			</section>
		</div>
	);
}

function Fact({ icon, title, body }: { icon: React.ReactNode; title: string; body: string }) {
	return (
		<div className="animate-fade-up flex gap-4 rounded-xl border p-5" style={{ animationDelay: "200ms" }}>
			<span className="bg-accent text-foreground flex size-10 shrink-0 items-center justify-center rounded-lg">
				{icon}
			</span>
			<div className="flex flex-col gap-1">
				<span className="font-semibold">{title}</span>
				<span className="text-muted-foreground text-sm leading-relaxed">{body}</span>
			</div>
		</div>
	);
}

/** Offers to install every app for offline use, until they all are. */
function OfflineBanner({ apps }: { apps: AppInfo[] }) {
	const offline = useOffline();
	const missing = apps.filter((a) => {
		const p = offline.packs[a.id];
		return p?.available && !p.installed && !offline.progress[a.id];
	});
	if (missing.length === 0) return null;
	const size = missing.reduce((n, a) => n + (offline.packs[a.id]?.available?.size ?? 0), 0);
	const names = missing.map((a) => a.name);
	const list = names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names.at(-1)}` : names[0];

	return (
		<section className="animate-fade-up relative flex items-center gap-5 overflow-hidden rounded-xl border px-6 py-5">
			<div aria-hidden className="grid-backdrop absolute inset-0 opacity-30" />
			<span className="bg-primary/15 text-primary relative flex size-11 shrink-0 items-center justify-center rounded-lg">
				<HugeiconsIcon icon={AirplaneModeIcon} size={22} strokeWidth={1.7} />
			</span>
			<div className="relative flex flex-1 flex-col gap-0.5">
				<span className="font-semibold">Edit anywhere, even without Wi-Fi</span>
				<span className="text-muted-foreground text-sm">
					Install {list} on this computer so {missing.length > 1 ? "they work" : "it works"} on a plane or
					anywhere offline. {formatBytes(size)} download.
				</span>
			</div>
			<Button
				className="relative"
				onClick={() => {
					for (const a of missing) offline.install(a.id);
				}}
			>
				<HugeiconsIcon icon={Download04Icon} size={16} />
				{missing.length > 1 ? "Install all" : "Install"}
			</Button>
		</section>
	);
}
