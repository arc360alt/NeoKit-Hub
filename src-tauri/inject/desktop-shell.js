// NeoKit desktop shell.
//
// Injected into every NeoKit app window before the page's own scripts run.
// It turns a NeoKit web app into something that behaves like a desktop app:
//   - the website's landing page is skipped (you go straight to the projects)
//   - links back to the landing page are hidden
//   - website-only pages (blog, changelog...) and other sites open in the
//     system browser instead of replacing the app
//   - finished downloads show a small "Show in Finder" (or Explorer/folder) toast
//   - on Windows/Linux, the menu shortcuts (Ctrl+1, Ctrl+R...) work without a menu bar
//
// The Rust side prepends `window.__NEOKIT_SHELL__ = { ...app config }`.
(function () {
	"use strict";
	if (window.top !== window) return; // only the top frame
	const cfg = window.__NEOKIT_SHELL__;
	if (!cfg || window.__neokitShell) return;

	const norm = (p) => (p.length > 1 ? p.replace(/\/+$/, "") : p);
	const startPath = norm(cfg.startPath);
	const isHome = (p) =>
		norm(p) !== startPath && cfg.homePaths.some((h) => norm(h) === norm(p));
	const isWebOnly = (p) =>
		cfg.webOnlyPaths.some((w) => {
			w = norm(w);
			p = norm(p);
			return p === w || p.startsWith(w + "/");
		});

	// Compare protocol + host rather than .origin: for the hub's own schemes
	// (neocut://localhost) the URL spec reports an opaque "null" origin.
	const sameOrigin = (url) => url.protocol === location.protocol && url.host === location.host;

	const invoke = (cmd, args) => {
		const ipc = window.__TAURI_INTERNALS__;
		if (ipc && typeof ipc.invoke === "function") return ipc.invoke(cmd, args);
		return Promise.reject(new Error("NeoKit bridge unavailable"));
	};

	const openExternal = (url) => {
		invoke("shell_bridge", { action: "openExternal", value: url }).catch(() => {
			// Fallback: the window's new-window handler also opens the browser.
			window.open(url, "_blank");
		});
	};

	// 1. Never show the landing page.
	if (isHome(location.pathname)) {
		location.replace(cfg.origin + cfg.startPath + location.search);
		return;
	}

	document.documentElement.setAttribute("data-neokit-desktop", cfg.id);

	// 2. Client-side navigations (Next.js router.push("/") etc.) to the landing page.
	for (const method of ["pushState", "replaceState"]) {
		const original = history[method];
		history[method] = function (state, title, url) {
			if (url != null) {
				try {
					const target = new URL(url, location.href);
					if (sameOrigin(target) && isHome(target.pathname)) {
						location.replace(cfg.origin + cfg.startPath);
						return;
					}
				} catch (_) {}
			}
			return original.apply(this, arguments);
		};
	}

	// 3. Link clicks: block landing-page links, send the rest of the web to the browser.
	document.addEventListener(
		"click",
		(event) => {
			if (event.defaultPrevented || event.button > 1) return;
			const a = event.target instanceof Element ? event.target.closest("a[href]") : null;
			if (!a || a.hasAttribute("download")) return;
			let url;
			try {
				url = new URL(a.getAttribute("href"), location.href);
			} catch (_) {
				return;
			}
			if (url.protocol === "mailto:" || url.protocol === "tel:") {
				event.preventDefault();
				event.stopImmediatePropagation();
				openExternal(url.href);
				return;
			}
			if (url.protocol !== "http:" && url.protocol !== "https:") return;
			if (sameOrigin(url)) {
				if (isHome(url.pathname)) {
					event.preventDefault();
					event.stopImmediatePropagation();
				} else if (isWebOnly(url.pathname)) {
					event.preventDefault();
					event.stopImmediatePropagation();
					openExternal(url.href);
				}
				return;
			}
			event.preventDefault();
			event.stopImmediatePropagation();
			openExternal(url.href);
		},
		true,
	);

	// 4. Hide links to the landing page (and the breadcrumb separator after them).
	const css = [
		"[data-neokit-hidden]{display:none!important}",
		...cfg.hideSelectors.map((s) => s + "{display:none!important}"),
		// Toast for finished downloads.
		"#neokit-toast{position:fixed;left:50%;bottom:24px;transform:translate(-50%,16px);opacity:0;z-index:2147483647;display:flex;align-items:center;gap:12px;padding:10px 12px 10px 16px;border-radius:12px;border:1px solid hsl(0 0% 18%);background:hsl(0 0% 9%);color:hsl(0 0% 90%);font:500 13px/1.3 Inter,ui-sans-serif,system-ui,sans-serif;box-shadow:0 12px 40px rgba(0,0,0,.45);transition:opacity .18s ease,transform .18s ease;pointer-events:none;max-width:min(560px,calc(100vw - 32px))}",
		"#neokit-toast.show{opacity:1;transform:translate(-50%,0);pointer-events:auto}",
		"#neokit-toast span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}",
		"#neokit-toast button{all:unset;cursor:pointer;padding:6px 10px;border-radius:8px;background:hsl(200 90% 52%);color:#fff;font-weight:600;white-space:nowrap}",
		"#neokit-toast button:hover{background:hsl(200 90% 46%)}",
	].join("\n");

	const hideHomeLinks = () => {
		for (const a of document.querySelectorAll("a[href]:not([data-neokit-hidden])")) {
			let url;
			try {
				url = new URL(a.getAttribute("href"), location.href);
			} catch (_) {
				continue;
			}
			if (!sameOrigin(url) || !isHome(url.pathname)) continue;
			const crumb = a.closest('li[data-slot="breadcrumb-item"], nav[aria-label="breadcrumb"] li');
			const target = crumb || a;
			target.setAttribute("data-neokit-hidden", "");
			const sep = crumb && crumb.nextElementSibling;
			if (sep && (sep.getAttribute("role") === "presentation" || sep.dataset.slot === "breadcrumb-separator")) {
				sep.setAttribute("data-neokit-hidden", "");
			}
		}
	};

	let scheduled = false;
	const schedule = () => {
		if (scheduled) return;
		scheduled = true;
		requestAnimationFrame(() => {
			scheduled = false;
			hideHomeLinks();
		});
	};

	const boot = () => {
		const style = document.createElement("style");
		style.id = "neokit-desktop-shell";
		style.textContent = css;
		document.head.appendChild(style);
		hideHomeLinks();
		new MutationObserver(schedule).observe(document.documentElement, {
			childList: true,
			subtree: true,
		});
	};
	if (document.readyState === "loading") {
		document.addEventListener("DOMContentLoaded", boot, { once: true });
	} else {
		boot();
	}

	// 5. Download toast, called from Rust when a download finishes.
	let toastTimer;
	const toast = ({ message, path }) => {
		let el = document.getElementById("neokit-toast");
		if (!el) {
			el = document.createElement("div");
			el.id = "neokit-toast";
			el.setAttribute("role", "status");
			document.body.appendChild(el);
		}
		el.replaceChildren();
		const text = document.createElement("span");
		text.textContent = message;
		el.appendChild(text);
		if (path) {
			const btn = document.createElement("button");
			btn.textContent = cfg.revealLabel;
			btn.onclick = () => invoke("shell_bridge", { action: "reveal", value: path }).catch(() => {});
			el.appendChild(btn);
		}
		requestAnimationFrame(() => el.classList.add("show"));
		clearTimeout(toastTimer);
		toastTimer = setTimeout(() => el.classList.remove("show"), 6000);
	};

	// 6. Keyboard shortcuts on Windows/Linux, where there is no menu bar to own
	// them. Same map as src/lib/shortcuts.ts in the hub.
	if (cfg.shortcuts) {
		const action = (e) => {
			if (e.key === "F11") return "fullscreen";
			if (e.key === "F5") return "reload";
			if (e.altKey && !e.ctrlKey && !e.shiftKey) {
				if (e.key === "ArrowLeft") return "back";
				if (e.key === "ArrowRight") return "forward";
				return null;
			}
			if (!e.ctrlKey || e.altKey || e.metaKey) return null;
			const m = /^Digit(\d)$/.exec(e.code);
			const digit = m && m[1];
			if (digit === "0") return e.shiftKey ? "zoom-reset" : "show-hub";
			if (digit && !e.shiftKey) return "open-nth:" + digit;
			if (e.shiftKey) return null;
			return (
				{ ",": "settings", r: "reload", "[": "back", "]": "forward", "=": "zoom-in", "+": "zoom-in", "-": "zoom-out" }[
					e.key.toLowerCase()
				] || null
			);
		};
		window.addEventListener(
			"keydown",
			(e) => {
				const a = action(e);
				if (!a) return;
				e.preventDefault();
				e.stopImmediatePropagation();
				invoke("menu_action", { action: a }).catch(() => {});
			},
			true,
		);
	}

	window.__neokitShell = Object.freeze({ toast, openExternal, app: cfg.id });
})();
