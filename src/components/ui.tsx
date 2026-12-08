import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, CheckCircle2, FolderOpen, Info, Loader2, X, XCircle } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { useStore } from "../lib/store";

export function Card({ children, className = "" }: { children: ReactNode; className?: string }) {
  return <div className={`card ${className}`}>{children}</div>;
}

export function SectionTitle({ children, right }: { children: ReactNode; right?: ReactNode }) {
  return (
    <div className="mb-3 flex items-center justify-between gap-2">
      <h2 className="text-sm font-semibold uppercase tracking-wide text-slate-500 dark:text-slate-400">{children}</h2>
      {right}
    </div>
  );
}

export function PageHeader({ title, subtitle, actions }: { title: ReactNode; subtitle?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="mb-5 flex flex-wrap items-start justify-between gap-3">
      <div className="min-w-0">
        <h1 className="truncate text-xl font-semibold">{title}</h1>
        {subtitle && <div className="muted mt-0.5 text-sm">{subtitle}</div>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}

export function Spinner({ className = "h-4 w-4" }: { className?: string }) {
  return <Loader2 className={`${className} animate-spin`} />;
}

/** Bouton qui affiche un indicateur pendant l'exécution de l'action asynchrone. */
export function AsyncButton({
  onClick,
  children,
  variant = "default",
  size,
  disabled,
  title,
  icon,
}: {
  onClick: () => Promise<unknown> | void;
  children?: ReactNode;
  variant?: "default" | "primary" | "success" | "danger" | "ghost";
  size?: "sm";
  disabled?: boolean;
  title?: string;
  icon?: ReactNode;
}) {
  const [busy, setBusy] = useState(false);
  return (
    <button
      type="button"
      title={title}
      aria-label={title}
      disabled={disabled || busy}
      className={`btn btn-${variant} ${size === "sm" ? "btn-sm" : ""}`}
      onClick={async (e) => {
        e.stopPropagation();
        setBusy(true);
        try {
          await onClick();
        } finally {
          setBusy(false);
        }
      }}
    >
      {busy ? <Spinner className="h-3.5 w-3.5" /> : icon}
      {children}
    </button>
  );
}

export function Modal({ title, children, onClose, footer, wide }: { title: ReactNode; children: ReactNode; onClose: () => void; footer?: ReactNode; wide?: boolean }) {
  useEffect(() => {
    const h = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4" onMouseDown={onClose}>
      <div className={`card w-full ${wide ? "max-w-3xl" : "max-w-lg"} max-h-[85vh] overflow-hidden flex flex-col`} onMouseDown={(e) => e.stopPropagation()} role="dialog" aria-modal>
        <div className="flex items-center justify-between border-b border-slate-200 px-4 py-3 dark:border-slate-800">
          <h3 className="font-semibold">{title}</h3>
          <button className="btn btn-ghost btn-sm" onClick={onClose} aria-label="Fermer">
            <X className="h-4 w-4" />
          </button>
        </div>
        <div className="overflow-auto px-4 py-4">{children}</div>
        {footer && <div className="flex justify-end gap-2 border-t border-slate-200 px-4 py-3 dark:border-slate-800">{footer}</div>}
      </div>
    </div>
  );
}

export function ConfirmDialog({
  title,
  message,
  confirmLabel,
  danger,
  onConfirm,
  onCancel,
  requireText,
}: {
  title: string;
  message: ReactNode;
  confirmLabel: string;
  danger?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
  /** Texte à saisir pour confirmer (actions risquées). */
  requireText?: string;
}) {
  const [typed, setTyped] = useState("");
  const ok = !requireText || typed.trim() === requireText;
  return (
    <Modal
      title={title}
      onClose={onCancel}
      footer={
        <>
          <button className="btn btn-default" onClick={onCancel}>
            Annuler
          </button>
          <button className={`btn ${danger ? "btn-danger" : "btn-primary"}`} disabled={!ok} onClick={onConfirm}>
            {confirmLabel}
          </button>
        </>
      }
    >
      <div className="space-y-3 text-sm">
        {message}
        {requireText && (
          <div>
            <label className="label">
              Saisissez <span className="font-mono font-semibold">{requireText}</span> pour confirmer
            </label>
            <input className="input" value={typed} onChange={(e) => setTyped(e.target.value)} autoFocus />
          </div>
        )}
      </div>
    </Modal>
  );
}

export function Field({ label, hint, children, error }: { label: ReactNode; hint?: ReactNode; children: ReactNode; error?: string | null }) {
  return (
    <div>
      <label className="label">{label}</label>
      {children}
      {error ? <p className="mt-1 text-xs text-red-600">{error}</p> : hint ? <p className="muted mt-1 text-xs">{hint}</p> : null}
    </div>
  );
}

export function TextInput(props: { value: string; onChange: (v: string) => void; placeholder?: string; mono?: boolean; type?: string; disabled?: boolean }) {
  return (
    <input
      className={`input ${props.mono ? "font-mono text-[13px]" : ""}`}
      value={props.value}
      type={props.type ?? "text"}
      disabled={props.disabled}
      placeholder={props.placeholder}
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => props.onChange(e.target.value)}
    />
  );
}

export function NumberInput({ value, onChange, placeholder, min = 0, max }: { value: number | null; onChange: (v: number | null) => void; placeholder?: string; min?: number; max?: number }) {
  const [text, setText] = useState(value == null ? "" : String(value));
  useEffect(() => setText(value == null ? "" : String(value)), [value]);
  const invalid = text.trim() !== "" && (!/^\d+$/.test(text.trim()) || Number(text) < min || (max != null && Number(text) > max));
  return (
    <input
      className={`input font-mono ${invalid ? "border-red-500" : ""}`}
      value={text}
      inputMode="numeric"
      placeholder={placeholder}
      onChange={(e) => {
        setText(e.target.value);
        const t = e.target.value.trim();
        if (t === "") onChange(null);
        else if (/^\d+$/.test(t) && Number(t) >= min && (max == null || Number(t) <= max)) onChange(Number(t));
      }}
    />
  );
}

export function PortInput({ value, onChange, placeholder }: { value: number | null; onChange: (v: number | null) => void; placeholder?: string }) {
  return <NumberInput value={value} onChange={onChange} placeholder={placeholder} min={1} max={65535} />;
}

export function Toggle({ checked, onChange, label, description }: { checked: boolean; onChange: (v: boolean) => void; label: ReactNode; description?: ReactNode }) {
  return (
    <label className="flex cursor-pointer items-start gap-3 py-1">
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        onClick={() => onChange(!checked)}
        className={`relative mt-0.5 inline-flex h-5 w-9 shrink-0 rounded-full transition-colors ${checked ? "bg-blue-600" : "bg-slate-300 dark:bg-slate-700"}`}
      >
        <span className={`absolute top-0.5 h-4 w-4 rounded-full bg-white shadow transition-transform ${checked ? "translate-x-4" : "translate-x-0.5"}`} />
      </button>
      <span className="min-w-0">
        <span className="block text-sm font-medium">{label}</span>
        {description && <span className="muted block text-xs">{description}</span>}
      </span>
    </label>
  );
}

export function Select<T extends string>({ value, onChange, options }: { value: T; onChange: (v: T) => void; options: { value: T; label: string }[] }) {
  return (
    <select className="input" value={value} onChange={(e) => onChange(e.target.value as T)}>
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

/** Champ de chemin avec sélecteur natif de fichier ou de dossier. */
export function PathInput({
  value,
  onChange,
  directory,
  filters,
  placeholder,
  allowApp,
}: {
  value: string;
  onChange: (v: string) => void;
  directory?: boolean;
  filters?: { name: string; extensions: string[] }[];
  placeholder?: string;
  /** Sous macOS, un bundle .app est un dossier : propose les deux modes. */
  allowApp?: boolean;
}) {
  const { toast } = useStore();
  const pick = async (dir: boolean) => {
    try {
      const r = await openDialog({ directory: dir, multiple: false, filters: dir ? undefined : filters, defaultPath: value || undefined });
      if (typeof r === "string") onChange(r);
    } catch (e) {
      toast("error", String(e));
    }
  };
  return (
    <div className="flex gap-2">
      <input className="input font-mono text-[13px]" value={value} placeholder={placeholder} spellCheck={false} onChange={(e) => onChange(e.target.value)} />
      <button type="button" className="btn btn-default" title="Parcourir…" onClick={() => pick(!!directory)}>
        <FolderOpen className="h-4 w-4" />
      </button>
      {allowApp && (
        <button type="button" className="btn btn-default" title="Choisir une application (.app)" onClick={() => pick(true)}>
          .app
        </button>
      )}
    </div>
  );
}

export function Tabs<T extends string>({ value, onChange, tabs }: { value: T; onChange: (v: T) => void; tabs: { value: T; label: ReactNode }[] }) {
  return (
    <div className="mb-4 flex gap-1 border-b border-slate-200 dark:border-slate-800">
      {tabs.map((t) => (
        <button
          key={t.value}
          onClick={() => onChange(t.value)}
          className={`-mb-px border-b-2 px-3 py-2 text-sm font-medium ${
            value === t.value ? "border-blue-600 text-blue-700 dark:text-blue-400" : "border-transparent text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
          }`}
        >
          {t.label}
        </button>
      ))}
    </div>
  );
}

export function EmptyState({ icon, title, children }: { icon: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center gap-2 px-6 py-14 text-center">
      <div className="text-slate-400">{icon}</div>
      <div className="font-medium">{title}</div>
      {children && <div className="muted max-w-md text-sm">{children}</div>}
    </div>
  );
}

export function Messages({ errors = [], warnings = [], info = [] }: { errors?: string[]; warnings?: string[]; info?: string[] }) {
  if (!errors.length && !warnings.length && !info.length) return null;
  return (
    <ul className="space-y-1 text-sm">
      {errors.map((m, i) => (
        <li key={`e${i}`} className="flex gap-2 text-red-700 dark:text-red-400">
          <XCircle className="mt-0.5 h-4 w-4 shrink-0" /> {m}
        </li>
      ))}
      {warnings.map((m, i) => (
        <li key={`w${i}`} className="flex gap-2 text-amber-700 dark:text-amber-400">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" /> {m}
        </li>
      ))}
      {info.map((m, i) => (
        <li key={`i${i}`} className="flex gap-2 text-slate-600 dark:text-slate-400">
          <Info className="mt-0.5 h-4 w-4 shrink-0" /> {m}
        </li>
      ))}
    </ul>
  );
}

export function Toasts() {
  const { toasts, dismiss } = useStore();
  const icon = { info: Info, success: CheckCircle2, error: XCircle, warn: AlertTriangle };
  const color = {
    info: "border-blue-200 dark:border-blue-900",
    success: "border-green-300 dark:border-green-900",
    error: "border-red-300 dark:border-red-900",
    warn: "border-amber-300 dark:border-amber-900",
  };
  const iconColor = { info: "text-blue-600", success: "text-green-600", error: "text-red-600", warn: "text-amber-600" };
  return (
    <div className="pointer-events-none fixed bottom-4 right-4 z-[60] flex w-96 max-w-[90vw] flex-col gap-2">
      {toasts.map((t) => {
        const I = icon[t.kind];
        return (
          <div key={t.id} className={`card pointer-events-auto flex items-start gap-2 border-l-4 px-3 py-2.5 text-sm ${color[t.kind]}`}>
            <I className={`mt-0.5 h-4 w-4 shrink-0 ${iconColor[t.kind]}`} />
            <div className="min-w-0 flex-1 break-words">{t.text}</div>
            <button className="text-slate-400 hover:text-slate-700" onClick={() => dismiss(t.id)} aria-label="Fermer">
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
