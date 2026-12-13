#!/usr/bin/env node
// Builds offline "packs" of the NeoKit apps: static copies the hub installs
// and serves from disk, so the editors work with no internet connection.
//
//   node scripts/build-packs.mjs                 # all apps, latest commit of each repo
//   node scripts/build-packs.mjs neocut          # one app
//   node scripts/build-packs.mjs --source neocut=../NeoCut   # build from a local checkout
//   node scripts/build-packs.mjs --base-url https://github.com/arc360alt/NeoKit-Hub/releases/download/packs
//   node scripts/build-packs.mjs --keep          # keep .packs-build/<app> afterwards, for debugging
//
// Output (packs-dist/):
//   <id>-<version>.zip   the static app
//   manifest.json        { packs: { <id>: { version, url, sha256, size, unpackedSize, ... } } }
//
// The apps are built from their own repos with a few desktop-only changes
// applied to a temporary copy (the repos themselves are never modified):
// static export instead of a server, marketing pages and server API routes
// removed, and the editor route made to work for any project id.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { zipSync } from "fflate";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WORK = path.join(ROOT, ".packs-build");
const OUT = path.join(ROOT, "packs-dist");
const BUN = ["npx", "-y", "bun@1.3.14"];

const MARKETING_ROUTES = [
	"api",
	"blog",
	"brand",
	"changelog",
	"contributors",
	"privacy",
	"roadmap",
	"sponsors",
	"terms",
	"rss.xml",
	"sitemap.ts",
	"robots.ts",
];

/** The landing page becomes a redirect to the project list. */
const REDIRECT_HOME = `"use client";
import { useEffect } from "react";
export default function Home() {
	useEffect(() => {
		window.location.replace("/projects");
	}, []);
	return null;
}
`;

/** Pre-renders the editor once, for a placeholder id; the hub serves it for every project. */
const EDITOR_LAYOUT = `export const dynamicParams = false;
export function generateStaticParams() {
	return [{ project_id: "_" }];
}
export default function EditorLayout({ children }: { children: React.ReactNode }) {
	return children;
}
`;

/** The static editor page reads its project id from the URL instead of build-time params. */
const PATHNAME_PARAMS = `import { usePathname } from "next/navigation";
const useParams = () => {
	const pathname = usePathname() ?? "";
	return { project_id: decodeURIComponent(pathname.split("/")[2] ?? "") };
};`;

const APPS = {
	neocut: {
		repo: "https://github.com/arc360alt/NeoCut.git",
		kind: "next",
		appDir: "apps/web",
		// The landing page becomes a redirect to /projects; the editor route
		// is pre-rendered once and serves every project id.
		redirectHome: true,
		editorRoute: true,
		env: {
			NODE_ENV: "production",
			NEXT_PUBLIC_SITE_URL: "https://cut.neokit.org",
			NEXT_PUBLIC_MARBLE_API_URL: "https://api.marblecms.com",
			// Only server routes use these, and they aren't part of the pack;
			// the env schema still wants values at build time.
			DATABASE_URL: "postgresql://offline:offline@localhost:5432/offline",
			BETTER_AUTH_SECRET: "offline-build-not-a-secret",
			UPSTASH_REDIS_REST_URL: "http://localhost:8079",
			UPSTASH_REDIS_REST_TOKEN: "offline",
			MARBLE_WORKSPACE_KEY: "offline",
			FREESOUND_CLIENT_ID: "offline",
			FREESOUND_API_KEY: "offline",
			PEXELS_API_KEY: "offline",
		},
		patch(dir) {
			// Bot protection and analytics need the hosted server; drop them offline.
			edit(dir, "next.config.ts", (s) => s.replace("withBotId(nextConfig)", "nextConfig"));
			edit(dir, "src/app/layout.tsx", (s) =>
				s
					.replace(/import \{ BotIdClient \} from "botid\/client";\n/, "")
					.replace(/\s*<BotIdClient protect=\{protectedRoutes\} \/>/, "")
					.replace(/<Script\s+src="https:\/\/cdn\.databuddy\.cc[\s\S]*?\/>/, ""),
			);
		},
	},
	neoimage: {
		repo: "https://github.com/arc360alt/NeoImage.git",
		kind: "next",
		appDir: "apps/web",
		redirectHome: true,
		editorRoute: true,
		env: { NODE_ENV: "production", NEXT_PUBLIC_SITE_URL: "https://image.neokit.org" },
		patch() {},
	},
	// Scatter isn't built here: NeoKit Hub installs its native (Rust) app
	// from the latest GitHub release of arc360alt/Scatter-rs instead.
	neotool: {
		repo: "https://github.com/arc360alt/NeoTool.git",
		kind: "next",
		appDir: "apps/web",
		// The home page is the tool picker, so it stays; no dynamic routes.
		redirectHome: false,
		editorRoute: false,
		env: { NODE_ENV: "production", NEXT_PUBLIC_SITE_URL: "https://tools.neokit.org" },
		// The converter's ffmpeg.wasm fallback loads its ~30 MB core from
		// jsDelivr on first use; ship it in the pack so it works offline.
		patch: (dir) => bundleFfmpegCore(dir),
	},
};

// ---------------------------------------------------------------------------

function run(cmd, args, opts = {}) {
	console.log(`  $ ${[cmd, ...args].join(" ")}`);
	execFileSync(cmd, args, { stdio: "inherit", ...opts });
}

function capture(cmd, args, opts = {}) {
	return execFileSync(cmd, args, { encoding: "utf8", ...opts }).trim();
}

function edit(dir, file, fn) {
	const p = path.join(dir, file);
	const before = fs.readFileSync(p, "utf8");
	const after = fn(before);
	if (after === before) throw new Error(`desktop patch did not apply to ${file}`);
	fs.writeFileSync(p, after);
}

function patchNextApp(web, cfg) {
	edit(web, "next.config.ts", (s) => {
		const out = s.replace(/output:\s*"standalone"/, 'output: "export"');
		// Static export can't optimise images at request time.
		return out.replace(
			/\nexport default /,
			"\nnextConfig.images = { ...(nextConfig.images ?? {}), unoptimized: true };\nexport default ",
		);
	});

	const app = path.join(web, "src/app");
	for (const route of MARKETING_ROUTES) {
		fs.rmSync(path.join(app, route), { recursive: true, force: true });
	}
	if (cfg.redirectHome) fs.writeFileSync(path.join(app, "page.tsx"), REDIRECT_HOME);
	if (!cfg.editorRoute) return;

	const editor = path.join(app, "editor/[project_id]");
	fs.writeFileSync(path.join(editor, "layout.tsx"), EDITOR_LAYOUT);
	edit(web, "src/app/editor/[project_id]/page.tsx", (s) =>
		s.replace(/import \{ useParams \} from "next\/navigation";/, PATHNAME_PARAMS),
	);
}

/**
 * Downloads the Google Fonts stylesheet linked from an HTML file, saves the
 * font files under <publicDir>/offline-fonts/ and points the page at the local copy.
 */
async function selfHostGoogleFonts(dir, htmlFile, publicDir) {
	const htmlPath = path.join(dir, htmlFile);
	let html = fs.readFileSync(htmlPath, "utf8");
	const link = html.match(/<link[^>]+href="(https:\/\/fonts\.googleapis\.com\/css2?[^"]+)"[^>]*>/);
	if (!link) return;
	// A modern user agent gets woff2 files.
	const ua =
		"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";
	const cssUrl = link[1].replaceAll("&amp;", "&");
	let css = await (await fetch(cssUrl, { headers: { "User-Agent": ua } })).text();
	const outDir = path.join(dir, publicDir, "offline-fonts");
	fs.mkdirSync(outDir, { recursive: true });
	const urls = [...new Set([...css.matchAll(/url\((https:\/\/fonts\.gstatic\.com\/[^)]+)\)/g)].map((m) => m[1]))];
	for (const [i, url] of urls.entries()) {
		const name = `f${i}${path.extname(new URL(url).pathname) || ".woff2"}`;
		fs.writeFileSync(path.join(outDir, name), Buffer.from(await (await fetch(url)).arrayBuffer()));
		css = css.replaceAll(url, `/offline-fonts/${name}`);
	}
	fs.writeFileSync(path.join(outDir, "fonts.css"), css);
	html = html
		.replace(link[0], '<link rel="stylesheet" href="/offline-fonts/fonts.css" />')
		.replace(/\s*<link rel="preconnect" href="https:\/\/fonts\.(googleapis|gstatic)\.com"[^>]*>/g, "");
	fs.writeFileSync(htmlPath, html);
	console.log(`  bundled ${urls.length} font files`);
}

/**
 * Downloads the @ffmpeg/core files the app would fetch from jsDelivr into
 * public/ffmpeg-core/ and points the app at them.
 */
async function bundleFfmpegCore(web) {
	const file = "src/lib/convert/ffmpeg.ts";
	const source = fs.readFileSync(path.join(web, file), "utf8");
	const match = source.match(/const CORE_BASE = "(https:\/\/cdn\.jsdelivr\.net\/npm\/@ffmpeg\/core@[^"]+)";/);
	if (!match) throw new Error(`desktop patch did not apply to ${file} (CORE_BASE not found)`);
	const outDir = path.join(web, "public", "ffmpeg-core");
	fs.mkdirSync(outDir, { recursive: true });
	for (const name of ["ffmpeg-core.js", "ffmpeg-core.wasm"]) {
		const res = await fetch(`${match[1]}/${name}`);
		if (!res.ok) throw new Error(`couldn't download ${name}: HTTP ${res.status}`);
		fs.writeFileSync(path.join(outDir, name), Buffer.from(await res.arrayBuffer()));
	}
	edit(web, file, (s) => s.replace(match[0], 'const CORE_BASE = "/ffmpeg-core";'));
	console.log("  bundled the ffmpeg.wasm core");
}

function walk(dir, base = dir, files = {}) {
	for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
		const full = path.join(dir, entry.name);
		if (entry.isDirectory()) walk(full, base, files);
		else files[path.relative(base, full).split(path.sep).join("/")] = fs.readFileSync(full);
	}
	return files;
}

async function buildApp(id, sourceOverride) {
	const cfg = APPS[id];
	const src = path.join(WORK, id);
	console.log(`\n▸ ${id}`);
	fs.rmSync(src, { recursive: true, force: true });
	fs.mkdirSync(WORK, { recursive: true });

	if (sourceOverride) {
		// Copy the local checkout (without node_modules / build output).
		fs.cpSync(path.resolve(sourceOverride), src, {
			recursive: true,
			filter: (p) => !/[/\\](node_modules|\.next|out|dist|\.turbo)([/\\]|$)/.test(p),
		});
	} else {
		run("git", ["clone", "--depth", "1", "--quiet", cfg.repo, src]);
	}

	let commit = "local";
	try {
		commit = capture("git", ["rev-parse", "--short", "HEAD"], { cwd: src });
	} catch {}
	// The copy is patched below; without .git, editors don't list it as a repo
	// with uncommitted changes. Builds read the commit from the environment.
	fs.rmSync(path.join(src, ".git"), { recursive: true, force: true });

	const web = path.join(src, cfg.appDir);
	const env = { ...process.env, ...cfg.env, NEXT_TELEMETRY_DISABLED: "1", GITHUB_SHA: commit, VERCEL_GIT_COMMIT_SHA: commit };
	// Installing must not see NODE_ENV=production: npm (and bun) then skip
	// devDependencies, where the build tools (vite, plugins...) live.
	const { NODE_ENV: _, ...installEnv } = env;
	let outDir;

	if (cfg.kind === "next") {
		patchNextApp(web, cfg);
		await cfg.patch(web);
		run(BUN[0], [...BUN.slice(1), "install"], { cwd: src, env: installEnv });
		run(BUN[0], [...BUN.slice(1), "x", "next", "build"], { cwd: web, env });
		outDir = path.join(web, "out");
	} else {
		await cfg.patch(web);
		run("npm", ["ci", "--include=dev", "--no-audit", "--no-fund"], { cwd: web, env: installEnv });
		run("npx", ["vite", "build"], { cwd: web, env });
		outDir = path.join(web, "dist");
	}

	const pkgVersion = JSON.parse(fs.readFileSync(path.join(web, "package.json"), "utf8")).version ?? "0.0.0";
	const date = new Date().toISOString().slice(0, 10).replaceAll("-", "");
	const version = `${date}-${commit}`;

	const files = walk(outDir);
	files["neokit-pack.json"] = Buffer.from(
		JSON.stringify({ id, version, appVersion: pkgVersion, commit, builtAt: new Date().toISOString() }, null, 2),
	);
	const unpackedSize = Object.values(files).reduce((n, b) => n + b.length, 0);
	const zip = zipSync(
		Object.fromEntries(Object.entries(files).map(([k, v]) => [k, new Uint8Array(v)])),
		{ level: 6 },
	);
	const zipName = `${id}-${version}.zip`;
	fs.mkdirSync(OUT, { recursive: true });
	for (const old of fs.readdirSync(OUT)) {
		if (old.startsWith(`${id}-`) && old.endsWith(".zip")) fs.rmSync(path.join(OUT, old));
	}
	fs.writeFileSync(path.join(OUT, zipName), zip);

	const sha256 = createHash("sha256").update(zip).digest("hex");
	if (!keep) fs.rmSync(src, { recursive: true, force: true });
	console.log(`  ✓ ${zipName}  ${(zip.length / 1e6).toFixed(1)} MB (${(unpackedSize / 1e6).toFixed(1)} MB unpacked)`);
	return { version, appVersion: pkgVersion, commit, file: zipName, sha256, size: zip.length, unpackedSize };
}

// ---------------------------------------------------------------------------

const args = process.argv.slice(2);
const sources = {};
let baseUrl = "";
let keep = false;
const ids = [];
for (let i = 0; i < args.length; i++) {
	if (args[i] === "--source") {
		const [id, p] = args[++i].split("=");
		sources[id] = p;
	} else if (args[i] === "--keep") {
		keep = true;
	} else if (args[i] === "--base-url") {
		baseUrl = args[++i].replace(/\/$/, "");
	} else ids.push(args[i]);
}
const targets = ids.length ? ids : Object.keys(APPS);
for (const id of targets) if (!APPS[id]) throw new Error(`unknown app "${id}"`);

const manifestPath = path.join(OUT, "manifest.json");
const manifest = fs.existsSync(manifestPath)
	? JSON.parse(fs.readFileSync(manifestPath, "utf8"))
	: { schema: 1, packs: {} };

// Drop apps that are no longer built here (Scatter went native), so their
// old zips stop being kept and the release cleanup removes them.
for (const id of Object.keys(manifest.packs)) if (!APPS[id]) delete manifest.packs[id];

for (const id of targets) {
	const pack = await buildApp(id, sources[id]);
	// Relative URLs resolve against the manifest's own location.
	manifest.packs[id] = { ...pack, url: baseUrl ? `${baseUrl}/${pack.file}` : pack.file };
}
manifest.generatedAt = new Date().toISOString();
if (!keep) fs.rmSync(WORK, { recursive: true, force: true });
fs.writeFileSync(manifestPath, JSON.stringify(manifest, null, 2));
console.log(`\nWrote ${path.relative(ROOT, manifestPath)}`);
