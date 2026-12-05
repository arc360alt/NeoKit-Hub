import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react";
import { DashboardSquare01Icon, GithubIcon, InformationCircleIcon, Settings02Icon } from "@hugeicons/core-free-icons";
import { hub, type AppInfo } from "../lib/hub";
import { cn } from "../lib/cn";
import { isMac, shortcut } from "../lib/platform";
import { AppLogo } from "./app-card";

export type Page = "apps" | "settings" | "about";

const NAV: { page: Page; label: string; icon: IconSvgElement }[] = [
	{ page: "apps", label: "Apps", icon: DashboardSquare01Icon },
	{ page: "settings", label: "Settings", icon: Settings02Icon },
	{ page: "about", label: "About", icon: InformationCircleIcon },
];

export function Sidebar({
	page,
	onPage,
	apps,
	onError,
}: {
	page: Page;
	onPage: (page: Page) => void;
	apps: AppInfo[];
	onError: (message: string) => void;
}) {
	return (
		<aside className="bg-sidebar flex w-60 shrink-0 flex-col border-r">
			{/* Space for the macOS traffic lights; doubles as a drag handle. Other systems have a real title bar. */}
			<div data-tauri-drag-region className={cn("shrink-0", isMac ? "h-[52px]" : "h-6")} />

			<div data-tauri-drag-region className="flex items-center gap-2.5 px-5 pb-6">
				<img
					src="/logos/neokit/logo.svg"
					alt=""
					width={28}
					height={28}
					className="pointer-events-none invert dark:invert-0"
					draggable={false}
				/>
				<span className="pointer-events-none text-lg font-bold tracking-tight">NeoKit</span>
				<span className="text-muted-foreground pointer-events-none mt-0.5 text-sm font-medium">Hub</span>
			</div>

			<nav className="flex flex-col gap-0.5 px-3">
				{NAV.map((item) => (
					<button
						key={item.page}
						type="button"
						onClick={() => onPage(item.page)}
						aria-current={page === item.page ? "page" : undefined}
						className={cn(
							"flex h-9 cursor-pointer items-center gap-3 rounded-md px-3 text-sm font-medium transition-colors",
							page === item.page
								? "bg-accent text-foreground"
								: "text-muted-foreground hover:text-foreground hover:bg-accent/60",
						)}
					>
						<HugeiconsIcon icon={item.icon} size={18} strokeWidth={1.7} />
						{item.label}
					</button>
				))}
			</nav>

			<div className="text-muted-foreground mt-7 px-6 pb-2 text-xs font-medium tracking-wide uppercase">
				Quick launch
			</div>
			<div className="flex flex-col gap-0.5 px-3">
				{apps.map((app, i) => (
					<button
						key={app.id}
						type="button"
						onClick={() => hub.openApp(app.id).catch((e) => onError(String(e)))}
						className="hover:bg-accent/60 group flex h-10 cursor-pointer items-center gap-3 rounded-md px-2 text-sm transition-colors"
					>
						<AppLogo app={app} size="sm" />
						<span className="flex-1 text-left font-medium">{app.name}</span>
						{app.running ? (
							<span className="bg-primary mr-1 size-1.5 rounded-full" aria-label="open" />
						) : (
							<kbd className="text-muted-foreground mr-1 hidden font-sans text-xs group-hover:inline">
								{shortcut(String(i + 1))}
							</kbd>
						)}
					</button>
				))}
			</div>

			<div className="mt-auto p-4">
				<button
					type="button"
					onClick={() => hub.openExternal("https://github.com/arc360alt/NeoKit")}
					className="hover:bg-accent/60 flex w-full cursor-pointer items-center gap-3 rounded-lg border p-3 text-left transition-colors"
				>
					<HugeiconsIcon icon={GithubIcon} size={18} className="shrink-0" />
					<span className="flex flex-col">
						<span className="text-sm font-medium">Free & open source</span>
						<span className="text-muted-foreground text-xs">Star NeoKit on GitHub</span>
					</span>
				</button>
			</div>
		</aside>
	);
}
