// Small shared UI primitives.
import { forwardRef, useEffect, useLayoutEffect, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ART } from "@/lib/art";
import { artworkUrl } from "@/lib/artwork";
import { PlayPauseGlyph } from "./motion";

export function cx(...parts: (string | false | null | undefined)[]) {
  return parts.filter(Boolean).join(" ");
}

// ---- Tooltip -----------------------------------------------------------------------------

export function Tooltip({ label, children, side = "top" }: { label: string; children: ReactNode; side?: "top" | "bottom" }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);
  const timer = useRef<number | undefined>(undefined);

  const show = () => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      const el = ref.current?.firstElementChild ?? ref.current;
      if (!el) return;
      const r = el.getBoundingClientRect();
      setPos({ x: r.left + r.width / 2, y: side === "top" ? r.top - 8 : r.bottom + 8 });
    }, 450);
  };
  const hide = () => {
    window.clearTimeout(timer.current);
    setPos(null);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);

  return (
    <span ref={ref} className="contents" onMouseEnter={show} onMouseLeave={hide} onMouseDown={hide}>
      {children}
      {pos &&
        createPortal(
          <div
            role="tooltip"
            className="pointer-events-none fixed z-[100] max-w-xs -translate-x-1/2 rounded-md bg-elevated px-2 py-1 text-xs font-medium text-fg shadow-lg shadow-black/40 fade-only"
            style={{
              left: Math.max(60, Math.min(pos.x, window.innerWidth - 60)),
              top: pos.y,
              transform: `translate(-50%, ${side === "top" ? "-100%" : "0"})`,
            }}
          >
            {label}
          </div>,
          document.body,
        )}
    </span>
  );
}

// ---- Buttons -----------------------------------------------------------------------------

type IconButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  label: string;
  active?: boolean;
  size?: "sm" | "md" | "lg";
  tooltipSide?: "top" | "bottom";
};

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, active, size = "md", className, children, tooltipSide, ...rest },
  ref,
) {
  const dims = size === "sm" ? "h-7 w-7" : size === "lg" ? "h-10 w-10" : "h-8 w-8";
  return (
    <Tooltip label={label} side={tooltipSide}>
      <button
        ref={ref}
        type="button"
        aria-label={label}
        aria-pressed={active}
        className={cx(
          "relative inline-flex shrink-0 items-center justify-center rounded-full transition-[color,scale] duration-150 enabled:active:scale-90 disabled:opacity-40",
          dims,
          active ? "text-accent hover:text-accent-hover" : "text-muted hover:text-fg",
          className,
        )}
        {...rest}
      >
        {children}
        {active && <span className="absolute bottom-0 h-1 w-1 rounded-full bg-accent" aria-hidden />}
      </button>
    </Tooltip>
  );
});

export function PlayCircle({ playing, onClick, size = 48, label }: { playing?: boolean; onClick: () => void; size?: number; label?: string }) {
  return (
    <button
      type="button"
      aria-label={label ?? (playing ? "Pause" : "Play")}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      className="inline-flex shrink-0 items-center justify-center rounded-full bg-accent text-on-accent shadow-lg shadow-black/30 transition-transform hover:scale-105 hover:bg-accent-hover active:scale-95"
      style={{ width: size, height: size }}
    >
      <PlayPauseGlyph playing={!!playing} size={size * 0.42} />
    </button>
  );
}

export function PlayGlyph({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="currentColor" aria-hidden>
      <path d="M4 2.6v10.8c0 .8.9 1.3 1.6.9l8.6-5.4c.6-.4.6-1.4 0-1.8L5.6 1.7C4.9 1.3 4 1.8 4 2.6z" />
    </svg>
  );
}

export function PauseGlyph({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="currentColor" aria-hidden>
      <rect x="3" y="2" width="3.6" height="12" rx="1" />
      <rect x="9.4" y="2" width="3.6" height="12" rx="1" />
    </svg>
  );
}

export function Button({
  variant = "secondary",
  className,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "primary" | "secondary" | "ghost" | "danger" }) {
  return (
    <button
      type="button"
      className={cx(
        "inline-flex h-9 items-center justify-center gap-2 rounded-full px-4 text-sm font-semibold transition-[color,background-color,border-color,scale] duration-150 enabled:active:scale-[0.97] disabled:opacity-50",
        variant === "primary" && "bg-accent text-on-accent hover:bg-accent-hover",
        variant === "secondary" && "border border-subtle/60 text-fg hover:border-fg",
        variant === "ghost" && "text-muted hover:bg-hover hover:text-fg",
        variant === "danger" && "bg-danger text-black hover:brightness-110",
        className,
      )}
      {...rest}
    />
  );
}

// ---- Artwork -----------------------------------------------------------------------------

export function Artwork({
  id,
  mosaic,
  alt = "",
  className,
  rounded = "rounded",
  icon,
}: {
  id?: string | null;
  mosaic?: string[];
  alt?: string;
  className?: string;
  rounded?: string;
  icon?: ReactNode;
}) {
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [id]);
  const url = artworkUrl(id);
  const base = cx("relative overflow-hidden bg-surface-2 shrink-0", rounded, className);

  if (url && !failed) {
    return (
      <div className={base}>
        <img src={url} alt={alt} loading="lazy" decoding="async" draggable={false} onError={() => setFailed(true)} className="h-full w-full object-cover" />
      </div>
    );
  }
  if (mosaic && mosaic.length >= 4) {
    return (
      <div className={cx(base, "grid grid-cols-2 grid-rows-2")}>
        {mosaic.slice(0, 4).map((m) => (
          <img key={m} src={artworkUrl(m) ?? ""} alt="" loading="lazy" draggable={false} className="h-full w-full object-cover" />
        ))}
      </div>
    );
  }
  if (mosaic && mosaic.length > 0) {
    return <Artwork id={mosaic[0]} alt={alt} className={className} rounded={rounded} />;
  }
  return (
    <div className={cx(base, "flex items-center justify-center text-subtle")} aria-hidden={!alt}>
      {icon ?? <img src={ART.cover} alt="" loading="lazy" draggable={false} className="h-full w-full object-cover" />}
    </div>
  );
}

// ---- Slider ------------------------------------------------------------------------------

export function Slider({
  value,
  max,
  onChange,
  onCommit,
  label,
  className,
  step = 1,
}: {
  value: number;
  max: number;
  onChange?: (v: number) => void;
  onCommit?: (v: number) => void;
  label: string;
  className?: string;
  step?: number;
}) {
  const pct = max > 0 ? Math.min(100, (value / max) * 100) : 0;
  return (
    <input
      type="range"
      aria-label={label}
      className={cx("mt-range", className)}
      min={0}
      max={max || 1}
      step={step}
      value={Math.min(value, max || 1)}
      style={{ "--fill": `${pct}%` } as React.CSSProperties}
      onChange={(e) => onChange?.(Number(e.target.value))}
      onPointerUp={(e) => onCommit?.(Number((e.target as HTMLInputElement).value))}
      onKeyUp={(e) => onCommit?.(Number((e.target as HTMLInputElement).value))}
    />
  );
}

// ---- Skeletons & empty states ------------------------------------------------------------

export function Skeleton({ className }: { className?: string }) {
  return <div className={cx("skeleton rounded", className)} aria-hidden />;
}

export function EmptyState({
  icon,
  art,
  title,
  description,
  action,
}: {
  icon?: ReactNode;
  /** Illustration URL; shown instead of `icon`. */
  art?: string;
  title: string;
  description?: string;
  action?: ReactNode;
}) {
  return (
    <div className="mx-auto flex max-w-md flex-col items-center px-6 py-16 text-center animate-in">
      {art ? (
        <img src={art} alt="" draggable={false} className="mb-6 h-40 w-40 rounded-2xl shadow-xl shadow-black/30" />
      ) : (
        icon && <div className="mb-4 text-subtle">{icon}</div>
      )}
      <h2 className="text-xl font-bold text-fg">{title}</h2>
      {description && <p className="mt-2 text-sm text-muted">{description}</p>}
      {action && <div className="mt-6">{action}</div>}
    </div>
  );
}

// ---- Dialog ------------------------------------------------------------------------------

export function Dialog({ title, onClose, children, width = 480 }: { title: string; onClose: () => void; children: ReactNode; width?: number }) {
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      if (e.key === "Tab" && panel.current) {
        // Simple focus trap.
        const f = panel.current.querySelectorAll<HTMLElement>("button, input, textarea, select, [tabindex]:not([tabindex='-1'])");
        if (f.length === 0) return;
        const first = f[0];
        const last = f[f.length - 1];
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault();
          last.focus();
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault();
          first.focus();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    panel.current?.querySelector<HTMLElement>("input, textarea, button")?.focus();
    return () => {
      window.removeEventListener("keydown", onKey);
      prev?.focus?.();
    };
  }, [onClose]);

  return createPortal(
    <div className="fixed inset-0 z-[90] flex items-center justify-center bg-black/70 p-6 fade-only" onMouseDown={onClose}>
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="max-h-full w-full overflow-auto rounded-lg bg-elevated p-6 shadow-2xl shadow-black/60 dialog-in"
        style={{ maxWidth: width }}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <h2 className="mb-4 text-2xl font-bold">{title}</h2>
        {children}
      </div>
    </div>,
    document.body,
  );
}

export function TextField({
  label,
  value,
  onChange,
  placeholder,
  multiline,
  type = "text",
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  multiline?: boolean;
  type?: string;
}) {
  const cls = "w-full rounded bg-surface-2 px-3 py-2 text-sm text-fg outline-none ring-1 ring-line placeholder:text-subtle focus:ring-fg";
  return (
    <label className="block">
      <span className="mb-1 block text-xs font-semibold text-muted">{label}</span>
      {multiline ? (
        <textarea className={cx(cls, "h-24 resize-none")} value={value} placeholder={placeholder} onChange={(e) => onChange(e.target.value)} />
      ) : (
        <input className={cls} type={type} value={value} placeholder={placeholder} onChange={(e) => onChange(e.target.value)} />
      )}
    </label>
  );
}

// ---- Playing indicator -------------------------------------------------------------------

export function EqualizerIcon({ playing }: { playing: boolean }) {
  return (
    <span className="inline-flex h-3.5 items-end gap-[2px]" aria-label={playing ? "Playing" : "Paused"}>
      {[0, 0.2, 0.4, 0.1].map((d, i) => (
        <span
          key={i}
          className={cx("w-[3px] rounded-sm bg-accent", playing ? "eq-bar h-full" : "h-1")}
          style={{ animationDelay: `${d}s`, animationPlayState: playing ? "running" : "paused" }}
        />
      ))}
    </span>
  );
}

// ---- Resize handle -----------------------------------------------------------------------

export function ResizeHandle({
  onResize,
  side,
  label,
}: {
  onResize: (dx: number, done: boolean) => void;
  side: "left" | "right";
  label: string;
}) {
  const start = useRef(0);
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      className={cx("group absolute top-0 z-10 h-full w-2 cursor-col-resize", side === "right" ? "-right-1" : "-left-1")}
      onPointerDown={(e) => {
        start.current = e.clientX;
        (e.target as HTMLElement).setPointerCapture(e.pointerId);
      }}
      onPointerMove={(e) => {
        if ((e.target as HTMLElement).hasPointerCapture(e.pointerId)) onResize(e.clientX - start.current, false);
      }}
      onPointerUp={(e) => {
        (e.target as HTMLElement).releasePointerCapture(e.pointerId);
        onResize(e.clientX - start.current, true);
      }}
    >
      <div className="mx-auto h-full w-px bg-transparent transition-colors group-hover:bg-subtle" />
    </div>
  );
}

/** Measure an element's width (for responsive card grids). */
export function useElementWidth<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return [ref, width] as const;
}
