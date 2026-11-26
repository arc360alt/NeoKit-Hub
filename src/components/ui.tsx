import { useEffect, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { cn } from "../lib/cn";

type Variant = "default" | "outline" | "ghost" | "secondary" | "primary";
type Size = "default" | "sm" | "lg" | "icon";

const variants: Record<Variant, string> = {
	default: "bg-foreground text-background hover:bg-foreground/90",
	primary: "bg-primary text-primary-foreground hover:bg-primary/90",
	outline: "border border-border bg-background hover:bg-accent",
	ghost: "bg-transparent hover:bg-accent",
	secondary: "bg-secondary text-secondary-foreground border border-secondary-border",
};
const sizes: Record<Size, string> = {
	default: "h-9 px-4",
	sm: "h-7 px-2.5 rounded-sm",
	lg: "h-10 px-5 text-base",
	icon: "size-8 rounded-sm",
};

export function Button({
	variant = "default",
	size = "default",
	className,
	...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: Size }) {
	return (
		<button
			type="button"
			className={cn(
				"inline-flex cursor-pointer items-center justify-center gap-2 rounded-md text-sm font-medium whitespace-nowrap transition-colors",
				"focus-visible:ring-ring focus-visible:ring-1 focus-visible:outline-none disabled:pointer-events-none disabled:opacity-50",
				"[&_svg]:pointer-events-none [&_svg]:shrink-0",
				variants[variant],
				sizes[size],
				className,
			)}
			{...props}
		/>
	);
}

export function Badge({ tone, children }: { tone: "blue" | "amber"; children: ReactNode }) {
	return (
		<span
			className={cn(
				"rounded-full border px-2.5 py-0.5 text-xs font-medium whitespace-nowrap",
				tone === "amber"
					? "border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-400"
					: "bg-secondary border-secondary-border text-secondary-foreground",
			)}
		>
			{children}
		</span>
	);
}

export function Switch({
	checked,
	onChange,
	label,
}: {
	checked: boolean;
	onChange: (value: boolean) => void;
	label: string;
}) {
	return (
		<button
			type="button"
			role="switch"
			aria-checked={checked}
			aria-label={label}
			onClick={() => onChange(!checked)}
			className={cn(
				"relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border transition-colors",
				checked ? "bg-primary border-primary" : "bg-accent border-border",
			)}
		>
			<span
				className={cn(
					"inline-block size-3.5 rounded-full bg-white shadow transition-transform",
					checked ? "translate-x-[18px]" : "translate-x-[2px]",
				)}
			/>
		</button>
	);
}

export function Segmented<T extends string>({
	value,
	options,
	onChange,
}: {
	value: T;
	options: { value: T; label: string; icon?: ReactNode }[];
	onChange: (value: T) => void;
}) {
	return (
		<div className="bg-accent/60 inline-flex rounded-md border p-0.5">
			{options.map((o) => (
				<button
					key={o.value}
					type="button"
					onClick={() => onChange(o.value)}
					aria-pressed={value === o.value}
					className={cn(
						"inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-sm px-3 text-sm transition-colors",
						value === o.value
							? "bg-background text-foreground shadow-sm"
							: "text-muted-foreground hover:text-foreground",
					)}
				>
					{o.icon}
					{o.label}
				</button>
			))}
		</div>
	);
}

/** A small popover menu anchored to its trigger. */
export function Menu({
	trigger,
	items,
	align = "end",
}: {
	trigger: (props: { onClick: () => void; "aria-expanded": boolean }) => ReactNode;
	items: { label: string; icon?: ReactNode; onSelect: () => void; separatorBefore?: boolean }[];
	align?: "start" | "end";
}) {
	const [open, setOpen] = useState(false);
	const ref = useRef<HTMLDivElement>(null);

	useEffect(() => {
		if (!open) return;
		const onDown = (e: MouseEvent) => {
			if (!ref.current?.contains(e.target as Node)) setOpen(false);
		};
		const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
		window.addEventListener("mousedown", onDown);
		window.addEventListener("keydown", onKey);
		return () => {
			window.removeEventListener("mousedown", onDown);
			window.removeEventListener("keydown", onKey);
		};
	}, [open]);

	return (
		<div ref={ref} className="relative">
			{trigger({ onClick: () => setOpen((o) => !o), "aria-expanded": open })}
			{open && (
				<div
					role="menu"
					className={cn(
						"bg-background animate-fade-up absolute bottom-full z-30 mb-2 min-w-52 rounded-lg border p-1 shadow-xl shadow-black/20",
						align === "end" ? "right-0" : "left-0",
					)}
				>
					{items.map((item) => (
						<div key={item.label}>
							{item.separatorBefore && <div className="bg-border my-1 h-px" />}
							<button
								type="button"
								role="menuitem"
								onClick={() => {
									setOpen(false);
									item.onSelect();
								}}
								className="hover:bg-accent flex w-full cursor-pointer items-center gap-2.5 rounded-sm px-2.5 py-1.5 text-left text-sm"
							>
								<span className="text-muted-foreground [&_svg]:size-4">{item.icon}</span>
								{item.label}
							</button>
						</div>
					))}
				</div>
			)}
		</div>
	);
}
