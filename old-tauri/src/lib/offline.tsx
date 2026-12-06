import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { hub, inTauri, type PackProgress, type PackStatus } from "./hub";

type Offline = {
	/** Offline-copy status per app id. */
	packs: Record<string, PackStatus>;
	/** Live install progress per app id. */
	progress: Record<string, PackProgress>;
	/** Set when the pack list couldn't be fetched (offline, or not published yet). */
	listError: string | null;
	checking: boolean;
	check: () => Promise<void>;
	install: (id: string) => Promise<void>;
	uninstall: (id: string) => Promise<void>;
};

const OfflineContext = createContext<Offline | null>(null);

export function useOffline() {
	const ctx = useContext(OfflineContext);
	if (!ctx) throw new Error("useOffline outside OfflineProvider");
	return ctx;
}

export function OfflineProvider({
	children,
	onChanged,
	onError,
}: {
	children: ReactNode;
	/** Called after an install or removal, so the app list can refresh. */
	onChanged: () => void;
	onError: (message: string) => void;
}) {
	const [packs, setPacks] = useState<Record<string, PackStatus>>({});
	const [progress, setProgress] = useState<Record<string, PackProgress>>({});
	const [listError, setListError] = useState<string | null>(null);
	const [checking, setChecking] = useState(false);

	const store = (list: PackStatus[]) => setPacks(Object.fromEntries(list.map((p) => [p.id, p])));

	const refreshLocal = useCallback(() => hub.packStatus().then(store).catch(() => {}), []);

	const check = useCallback(async () => {
		if (!inTauri) {
			setListError("Offline copies need the desktop app.");
			return;
		}
		setChecking(true);
		try {
			const [list, error] = await hub.checkPacks();
			store(list);
			setListError(error);
		} catch (e) {
			setListError(String(e));
		} finally {
			setChecking(false);
		}
	}, []);

	useEffect(() => {
		refreshLocal();
		check();
		const unlisten = hub.onPackProgress((p) => {
			setProgress((prev) => ({ ...prev, [p.id]: p }));
			if (p.phase === "done" || p.phase === "error") {
				refreshLocal();
				onChanged();
				setTimeout(
					() =>
						setProgress((prev) => {
							const { [p.id]: _, ...rest } = prev;
							return rest;
						}),
					p.phase === "error" ? 0 : 1200,
				);
			}
		});
		// Re-check when the connection comes back.
		const onOnline = () => check();
		window.addEventListener("online", onOnline);
		return () => {
			unlisten.then((f) => f());
			window.removeEventListener("online", onOnline);
		};
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, []);

	const install = useCallback(
		async (id: string) => {
			setProgress((prev) => ({
				...prev,
				[id]: { id, phase: "downloading", received: 0, total: packs[id]?.available?.size ?? 0, message: null },
			}));
			try {
				await hub.installPack(id);
			} catch (e) {
				onError(String(e));
				setProgress((prev) => {
					const { [id]: _, ...rest } = prev;
					return rest;
				});
			}
			await refreshLocal();
			onChanged();
		},
		[packs, onChanged, onError, refreshLocal],
	);

	const uninstall = useCallback(
		async (id: string) => {
			try {
				await hub.uninstallPack(id);
			} catch (e) {
				onError(String(e));
			}
			await refreshLocal();
			onChanged();
		},
		[onChanged, onError, refreshLocal],
	);

	const value = useMemo(
		() => ({ packs, progress, listError, checking, check, install, uninstall }),
		[packs, progress, listError, checking, check, install, uninstall],
	);
	return <OfflineContext.Provider value={value}>{children}</OfflineContext.Provider>;
}
