import { useEffect } from "react";
import { hub, inTauri } from "./hub";
import { isMac } from "./platform";

/**
 * Keyboard shortcuts for Windows and Linux. On macOS the native menu bar owns
 * them; elsewhere the hub has no menu bar (it looked out of place), so the
 * same shortcuts are handled here and in the app windows' desktop shell
 * (src-tauri/inject/desktop-shell.js, which has a copy of this map).
 */
export function shortcutAction(e: KeyboardEvent): string | null {
	if (e.key === "F11") return "fullscreen";
	if (e.key === "F5") return "reload";
	if (e.altKey && !e.ctrlKey && !e.shiftKey) {
		if (e.key === "ArrowLeft") return "back";
		if (e.key === "ArrowRight") return "forward";
		return null;
	}
	if (!e.ctrlKey || e.altKey || e.metaKey) return null;
	const digit = /^Digit(\d)$/.exec(e.code)?.[1];
	if (digit === "0") return e.shiftKey ? "zoom-reset" : "show-hub";
	if (digit && !e.shiftKey) return `open-nth:${digit}`;
	if (e.shiftKey) return null;
	switch (e.key.toLowerCase()) {
		case ",":
			return "settings";
		case "r":
			return "reload";
		case "[":
			return "back";
		case "]":
			return "forward";
		case "=":
		case "+":
			return "zoom-in";
		case "-":
			return "zoom-out";
	}
	return null;
}

export function useMenuShortcuts(onError: (e: unknown) => void) {
	useEffect(() => {
		if (isMac || !inTauri) return;
		const onKey = (e: KeyboardEvent) => {
			const action = shortcutAction(e);
			if (!action) return;
			e.preventDefault();
			hub.menuAction(action).catch(onError);
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [onError]);
}
