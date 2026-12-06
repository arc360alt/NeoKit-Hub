import { HugeiconsIcon } from "@hugeicons/react";
import {
	AirplaneModeIcon,
	ArrowRight01Icon,
	Delete02Icon,
	Download04Icon,
	GithubIcon,
	Globe02Icon,
	MoreHorizontalIcon,
	PlusSignIcon,
	RefreshIcon,
} from "@hugeicons/core-free-icons";
import { useState } from "react";
import { formatBytes, hub, hostOf, type AppInfo, type Reachability } from "../lib/hub";
import { useOffline } from "../lib/offline";
import { Badge, Button, Menu } from "./ui";
import { cn } from "../lib/cn";

export function StatusDot({ app, reach }: { app: AppInfo; reach: Reachability }) {
	// An installed offline copy is always ready, connection or not.
	const state = app.running ? "running" : app.source === "offline" ? "online" : reach;
	const label = {
		running: "Open",
		online: app.source === "offline" ? "Works offline" : "Ready",
		offline: "Needs internet",
		checking: "Checking…",
	}[state];
	return (
		<span className="text-muted-foreground inline-flex items-center gap-1.5 text-xs">
			<span
				className={cn(
					"size-1.5 rounded-full",
					state === "running" && "bg-primary shadow-[0_0_0_3px] shadow-primary/20",
					state === "online" && "bg-constructive",
					state === "offline" && "bg-caution",
					state === "checking" && "bg-muted-foreground/50 animate-pulse",
				)}
			/>
			{label}
		</span>
	);
}

export function AppLogo({ app, size = "md" }: { app: AppInfo; size?: "sm" | "md" | "lg" }) {
	const box = { sm: "size-8 rounded-md", md: "size-11 rounded-lg", lg: "size-14 rounded-xl" }[size];
	const img = { sm: 18, md: 24, lg: 30 }[size];
	return (
		<span className={cn("bg-tile flex shrink-0 items-center justify-center", box)}>
			<img src={app.logo} alt="" width={img} height={img} draggable={false} />
		</span>
	);
}

export function AppCard({
	app,
	reach,
	index,
	onError,
}: {
	app: AppInfo;
	reach: Reachability;
	index: number;
	onError: (message: string) => void;
}) {
	const [opening, setOpening] = useState(false);
	const offline = useOffline();
	const pack = offline.packs[app.id];
	const progress = offline.progress[app.id];
	const host =
		app.source === "offline"
			? "On this computer"
			: app.source === "custom"
				? `${hostOf(app.effectiveOrigin)} · custom source`
				: hostOf(app.effectiveOrigin);

	const open = async (newWindow = false) => {
		setOpening(true);
		try {
			await hub.openApp(app.id, newWindow);
		} catch (e) {
			onError(String(e));
		} finally {
			setTimeout(() => setOpening(false), 400);
		}
	};

	return (
		<article
			className="bg-card/70 animate-fade-up group flex flex-col overflow-hidden rounded-xl border"
			style={{ animationDelay: `${index * 60}ms` }}
		>
			<button
				type="button"
				onClick={() => open()}
				aria-label={`Open ${app.name}`}
				className="relative mx-4 mt-4 flex h-36 cursor-pointer items-center justify-center overflow-hidden rounded-lg border"
			>
				<div aria-hidden className="grid-backdrop absolute inset-0 opacity-50" />
				<div
					aria-hidden
					className="bg-primary/0 group-hover:bg-primary/[0.04] absolute inset-0 transition-colors"
				/>
				<span className="relative flex flex-col items-center gap-3 transition-transform duration-300 group-hover:-translate-y-0.5">
					<AppLogo app={app} size="lg" />
					<span className="text-2xl font-bold tracking-tighter">{app.kind}</span>
				</span>
			</button>

			<div className="flex items-start justify-between gap-3 px-5 pt-4">
				<div className="flex min-w-0 flex-col">
					<span className="text-lg leading-tight font-semibold">{app.name}</span>
					<span className="text-muted-foreground truncate text-sm" title={app.effectiveOrigin}>
						{host}
					</span>
				</div>
				<Badge tone={app.badge}>{app.kind}</Badge>
			</div>

			<p className="text-muted-foreground flex-1 px-5 pt-3 text-sm leading-relaxed">{app.description}</p>

			<OfflineStrip app={app} />

			<div className="flex items-center justify-between gap-3 px-5 pt-4 pb-5">
				<StatusDot app={app} reach={reach} />
				<div className="flex items-center gap-2">
					<Menu
						trigger={(props) => (
							<Button variant="ghost" size="icon" aria-label={`More options for ${app.name}`} {...props}>
								<HugeiconsIcon icon={MoreHorizontalIcon} size={18} />
							</Button>
						)}
						items={[
							{
								label: "Open in new window",
								icon: <HugeiconsIcon icon={PlusSignIcon} />,
								onSelect: () => open(true),
							},
							...(pack?.installed
								? [
										...(pack.updateAvailable
											? [
													{
														label: "Update offline copy",
														icon: <HugeiconsIcon icon={RefreshIcon} />,
														onSelect: () => offline.install(app.id),
													},
												]
											: []),
										{
											label: "Remove offline copy",
											icon: <HugeiconsIcon icon={Delete02Icon} />,
											onSelect: () => offline.uninstall(app.id),
										},
									]
								: []),
							{
								label: "Open in browser",
								icon: <HugeiconsIcon icon={Globe02Icon} />,
								onSelect: () => hub.openInBrowser(app.id).catch((e) => onError(String(e))),
							},
							{
								label: "View source on GitHub",
								icon: <HugeiconsIcon icon={GithubIcon} />,
								onSelect: () => hub.openExternal(app.repo),
								separatorBefore: true,
							},
						]}
					/>
					<Button onClick={() => open()} disabled={opening || !!progress} className="min-w-[5.5rem]">
						{app.running ? "Switch to" : "Open"}
						<HugeiconsIcon icon={ArrowRight01Icon} size={16} />
					</Button>
				</div>
			</div>
		</article>
	);
}

/** Install state of the app's offline copy, with an Install button or progress bar. */
function OfflineStrip({ app }: { app: AppInfo }) {
	const offline = useOffline();
	const pack = offline.packs[app.id];
	const progress = offline.progress[app.id];

	if (progress && progress.phase !== "error") {
		const pct = progress.total ? Math.min(100, (progress.received / progress.total) * 100) : 0;
		const label =
			progress.phase === "downloading"
				? `Downloading ${formatBytes(progress.received)} of ${formatBytes(progress.total)}`
				: progress.phase === "verifying"
					? "Checking download…"
					: progress.phase === "installing"
						? "Installing…"
						: "Installed";
		return (
			<div className="mx-5 mt-4 flex flex-col gap-2 rounded-lg border px-3 py-2.5">
				<span className="text-muted-foreground text-xs">{label}</span>
				<div className="bg-accent h-1.5 overflow-hidden rounded-full">
					<div
						className={cn(
							"bg-primary h-full rounded-full transition-[width] duration-300",
							progress.phase !== "downloading" && "animate-pulse",
						)}
						style={{ width: `${progress.phase === "downloading" ? pct : 100}%` }}
					/>
				</div>
			</div>
		);
	}

	if (pack?.installed) {
		return (
			<div className="mx-5 mt-4 flex items-center gap-2.5 rounded-lg border px-3 py-2.5">
				<HugeiconsIcon icon={AirplaneModeIcon} size={16} className="text-constructive shrink-0" />
				<span className="text-muted-foreground flex-1 text-xs">
					Installed · {formatBytes(pack.diskSize)}
				</span>
				{pack.updateAvailable && (
					<Button size="sm" variant="secondary" onClick={() => offline.install(app.id)}>
						Update
					</Button>
				)}
			</div>
		);
	}

	if (pack?.available) {
		return (
			<div className="mx-5 mt-4 flex items-center gap-2.5 rounded-lg border border-dashed px-3 py-2">
				<HugeiconsIcon icon={AirplaneModeIcon} size={16} className="text-muted-foreground shrink-0" />
				<span className="text-muted-foreground flex-1 text-xs">
					Offline use · {formatBytes(pack.available.size)}
				</span>
				<Button size="sm" variant="outline" onClick={() => offline.install(app.id)}>
					<HugeiconsIcon icon={Download04Icon} size={14} />
					Install
				</Button>
			</div>
		);
	}

	return null;
}
