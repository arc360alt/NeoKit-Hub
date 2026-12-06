import { HugeiconsIcon } from "@hugeicons/react";
import { ArrowUpRight01Icon, GithubIcon, Globe02Icon } from "@hugeicons/core-free-icons";
import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { hub, inTauri, type AppInfo } from "../lib/hub";
import { AppLogo } from "../components/app-card";
import { Button } from "../components/ui";

export function AboutPage({ apps }: { apps: AppInfo[] }) {
	const [version, setVersion] = useState("dev");
	useEffect(() => {
		if (inTauri) getVersion().then(setVersion).catch(() => {});
	}, []);

	return (
		<div className="mx-auto flex w-full max-w-3xl flex-col gap-8 px-10 pt-2 pb-12">
			<section className="animate-fade-up relative overflow-hidden rounded-xl border">
				<div aria-hidden className="grid-backdrop absolute inset-0 opacity-40" />
				<div className="relative flex flex-col items-center gap-4 px-8 py-12 text-center">
					<img
						src="/logos/neokit/logo.svg"
						alt=""
						width={56}
						height={56}
						className="invert dark:invert-0"
						draggable={false}
					/>
					<div className="flex flex-col gap-1">
						<h1 className="text-3xl font-bold tracking-tight">NeoKit Hub</h1>
						<span className="text-muted-foreground text-sm">Version {version}</span>
					</div>
					<p className="text-muted-foreground max-w-md text-base leading-relaxed">
						Open source creative tools that run on your device. Private, free and no account needed.
					</p>
					<div className="flex gap-3 pt-2">
						<Button onClick={() => hub.openExternal("https://neokit.org")}>
							<HugeiconsIcon icon={Globe02Icon} size={16} />
							neokit.org
						</Button>
						<Button variant="outline" onClick={() => hub.openExternal("https://github.com/arc360alt/NeoKit")}>
							<HugeiconsIcon icon={GithubIcon} size={16} />
							GitHub
						</Button>
					</div>
				</div>
			</section>

			<section className="animate-fade-up flex flex-col gap-3" style={{ animationDelay: "80ms" }}>
				<h2 className="text-base font-semibold">Included apps</h2>
				<div className="bg-card/70 divide-y rounded-xl border">
					{apps.map((app) => (
						<button
							key={app.id}
							type="button"
							onClick={() => hub.openExternal(app.repo)}
							className="hover:bg-accent/50 flex w-full cursor-pointer items-center gap-4 px-5 py-3.5 text-left transition-colors first:rounded-t-xl last:rounded-b-xl"
						>
							<AppLogo app={app} size="sm" />
							<span className="flex flex-1 flex-col">
								<span className="text-sm font-medium">{app.name}</span>
								<span className="text-muted-foreground text-xs">{app.tagline}</span>
							</span>
							<span className="text-muted-foreground inline-flex items-center gap-1 text-xs">
								Source
								<HugeiconsIcon icon={ArrowUpRight01Icon} size={14} />
							</span>
						</button>
					))}
				</div>
				<p className="text-muted-foreground text-xs leading-relaxed">
					NeoCut and NeoImage are built on OpenCut. All NeoKit apps are MIT licensed.
				</p>
			</section>
		</div>
	);
}
