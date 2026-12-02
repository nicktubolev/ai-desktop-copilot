import { ChevronDown, CircleX, Info, TriangleExclamationPoint, X, type LucideIcon } from "lucide-react";
import type { ButtonHTMLAttributes, ReactNode, SelectHTMLAttributes } from "react";

/** Joins class names, skipping falsy ones. */
export function cx(...classes: (string | false | null | undefined)[]): string {
  return classes.filter(Boolean).join(" ");
}

type IconButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  icon: LucideIcon;
  label: string;
  tone?: "ghost" | "primary" | "danger";
  size?: "sm" | "md" | "lg";
};

const iconButtonSize = { sm: "size-7", md: "size-9", lg: "size-10" } as const;
const iconSize = { sm: 14, md: 17, lg: 18 } as const;
const iconButtonTone = {
  ghost: "text-zinc-600 hover:bg-black/5 hover:text-zinc-900 dark:text-zinc-300 dark:hover:bg-white/10 dark:hover:text-white",
  primary: "bg-gradient-to-b from-blue-500 to-indigo-600 text-white shadow-md shadow-indigo-900/30 hover:from-blue-400 hover:to-indigo-500",
  danger: "bg-gradient-to-b from-rose-500 to-red-600 text-white shadow-md shadow-red-900/30",
} as const;

/** A round, icon-only button; `label` is its accessible name and tooltip. */
export function IconButton({ icon: Icon, label, tone = "ghost", size = "md", className, ...rest }: IconButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      className={cx(
        "grid shrink-0 place-items-center rounded-full transition disabled:pointer-events-none disabled:opacity-35",
        iconButtonSize[size],
        iconButtonTone[tone],
        className,
      )}
      {...rest}
    >
      <Icon size={iconSize[size]} strokeWidth={2} />
    </button>
  );
}

type PillProps = ButtonHTMLAttributes<HTMLButtonElement> & { icon?: LucideIcon; active?: boolean };

/** A compact rounded button for toolbars and inline actions. */
export function Pill({ icon: Icon, active, className, children, ...rest }: PillProps) {
  return (
    <button
      type="button"
      className={cx(
        "inline-flex h-7 shrink-0 items-center gap-1.5 rounded-full border px-2.5 text-xs font-medium transition",
        active
          ? "border-blue-500/40 bg-blue-500/15 text-blue-700 dark:text-blue-200"
          : "border-black/10 bg-white/50 text-zinc-700 hover:bg-white/80 dark:border-white/10 dark:bg-white/5 dark:text-zinc-200 dark:hover:bg-white/10",
        className,
      )}
      {...rest}
    >
      {Icon && <Icon size={13} strokeWidth={2.2} />}
      {children}
    </button>
  );
}

type SelectProps = SelectHTMLAttributes<HTMLSelectElement> & { compact?: boolean };

/** A native select styled to match the pills, with its own chevron. */
export function Select({ compact, className, children, ...rest }: SelectProps) {
  return (
    <span className={cx("relative inline-flex min-w-0", className)}>
      <select
        className={cx(
          "w-full min-w-0 appearance-none truncate rounded-full border border-black/10 bg-white/50 pr-7 text-zinc-800 transition outline-none hover:bg-white/80 focus-visible:ring-2 focus-visible:ring-blue-500/50 dark:border-white/10 dark:bg-white/5 dark:text-zinc-100 dark:hover:bg-white/10",
          compact ? "h-7 pl-2.5 text-xs font-medium" : "h-8 pl-3 text-sm",
        )}
        {...rest}
      >
        {children}
      </select>
      <ChevronDown size={13} className="pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2 text-zinc-500" />
    </span>
  );
}

type SwitchProps = { checked: boolean; onChange: (checked: boolean) => void; label: string };

export function Switch({ checked, onChange, label }: SwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={cx(
        "relative h-[22px] w-[38px] shrink-0 rounded-full transition-colors",
        checked ? "bg-blue-500" : "bg-zinc-300 dark:bg-white/15",
      )}
    >
      <span className={cx("absolute top-0.5 size-[18px] rounded-full bg-white shadow transition-all", checked ? "left-[18px]" : "left-0.5")} />
    </button>
  );
}

/** A grouped settings card in the style of macOS System Settings. */
export function Card({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="space-y-2">
      <h3 className="px-1 text-[11px] font-semibold tracking-wider text-zinc-500 uppercase">{title}</h3>
      <div className="divide-y divide-black/5 overflow-hidden rounded-2xl border border-black/5 bg-white/60 shadow-sm dark:divide-white/5 dark:border-white/10 dark:bg-white/[0.04]">
        {children}
      </div>
    </section>
  );
}

/** One labelled row of a card; `control` sits on the right, `children` below the label. */
export function Row({ label, hint, control, children }: { label: string; hint?: ReactNode; control?: ReactNode; children?: ReactNode }) {
  return (
    <div className="space-y-2 px-4 py-3">
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0">
          <div className="text-[13px] text-zinc-900 dark:text-zinc-100">{label}</div>
          {hint && <div className="mt-0.5 text-xs leading-snug text-zinc-500">{hint}</div>}
        </div>
        {control}
      </div>
      {children}
    </div>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="rounded-md border border-black/10 bg-white/70 px-1.5 py-0.5 font-sans text-[11px] text-zinc-600 shadow-[0_1px_0_rgba(0,0,0,0.08)] dark:border-white/15 dark:bg-white/10 dark:text-zinc-300">
      {children}
    </kbd>
  );
}

const bannerTone = {
  info: { icon: Info, className: "border-blue-500/25 bg-blue-500/10 text-blue-900 dark:text-blue-100" },
  warning: { icon: TriangleExclamationPoint, className: "border-amber-500/30 bg-amber-500/10 text-amber-900 dark:text-amber-100" },
  danger: { icon: CircleX, className: "border-red-500/30 bg-red-500/10 text-red-900 dark:text-red-100" },
} as const;

type BannerProps = { tone: keyof typeof bannerTone; children: ReactNode; actions?: ReactNode; onDismiss?: () => void };

/** A floating rounded notice; `actions` are small inline buttons. */
export function Banner({ tone, children, actions, onDismiss }: BannerProps) {
  const { icon: Icon, className } = bannerTone[tone];
  return (
    <div className={cx("mx-3 mb-2 flex items-start gap-2.5 rounded-xl border px-3 py-2 text-[13px] backdrop-blur-md see-through:bg-white/90 dark:see-through:bg-zinc-900/90", className)}>
      <Icon size={16} className="mt-0.5 shrink-0 opacity-80" />
      <div className="min-w-0 flex-1 leading-snug">
        {children}
        {actions && <div className="mt-1.5 flex flex-wrap gap-1.5">{actions}</div>}
      </div>
      {onDismiss && <IconButton icon={X} label="Dismiss" size="sm" onClick={onDismiss} className="-my-1 -mr-1" />}
    </div>
  );
}

/** A small text action used inside banners and message footers. */
export function TextAction({ className, ...rest }: ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      className={cx("rounded-md px-1.5 py-0.5 text-xs font-medium underline-offset-2 hover:bg-black/5 hover:underline dark:hover:bg-white/10", className)}
      {...rest}
    />
  );
}
