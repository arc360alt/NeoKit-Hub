/** Which desktop OS the hub runs on, so labels and shortcuts match it. */
export type Platform = "macos" | "windows" | "linux";

const ua = typeof navigator === "undefined" ? "" : `${navigator.platform} ${navigator.userAgent}`;

export const platform: Platform = /Mac|iPhone|iPad/.test(ua) ? "macos" : /Win/.test(ua) ? "windows" : "linux";
export const isMac = platform === "macos";

/** "macOS", "Windows" or "Linux". */
export const platformName = { macos: "macOS", windows: "Windows", linux: "Linux" }[platform];

/** What to call this computer in prose: "your Mac", "your Windows PC", "your Linux PC". */
export const deviceName = { macos: "Mac", windows: "Windows PC", linux: "Linux PC" }[platform];

/** A shortcut label in this platform's style: `shortcut("1")` is "⌘1" on macOS, "Ctrl+1" elsewhere. */
export const shortcut = (key: string) => (isMac ? `⌘${key}` : `Ctrl+${key}`);

/** Fills `{device}` in text from apps.json. */
export const fillPlatform = (text: string) => text.replaceAll("{device}", deviceName);

if (typeof document !== "undefined") document.documentElement.dataset.platform = platform;
