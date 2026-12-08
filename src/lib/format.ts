import type { HealthState, LogLevel, Status } from "../api/types";

export function formatBytes(n: number): string {
  if (!n) return "0 o";
  const units = ["o", "Ko", "Mo", "Go", "To"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toLocaleString("fr-FR", { maximumFractionDigits: v < 10 && i > 0 ? 1 : 0 })} ${units[i]}`;
}

export function formatPercent(v: number): string {
  return `${v.toLocaleString("fr-FR", { maximumFractionDigits: v < 10 ? 1 : 0 })} %`;
}

export function formatDuration(secs: number | null | undefined): string {
  if (secs == null) return "—";
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = Math.floor(secs % 60);
  if (d > 0) return `${d} j ${h} h`;
  if (h > 0) return `${h} h ${m} min`;
  if (m > 0) return `${m} min ${s} s`;
  return `${s} s`;
}

export function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "—";
  return d.toLocaleString("fr-FR", { dateStyle: "short", timeStyle: "medium" });
}

export function formatTime(iso: string): string {
  const d = new Date(iso);
  return d.toLocaleTimeString("fr-FR", { hour12: false }) + "." + String(d.getMilliseconds()).padStart(3, "0");
}

export const STATUS_LABEL: Record<Status, string> = {
  stopped: "Arrêté",
  starting: "Démarrage en cours",
  running: "Démarré",
  stopping: "Arrêt en cours",
  error: "Erreur",
};

/** Couleurs imposées : vert = démarré, gris = arrêté, orange = opération en cours, rouge = erreur. */
export const STATUS_DOT: Record<Status, string> = {
  stopped: "bg-slate-400",
  starting: "bg-orange-500 animate-pulse",
  running: "bg-green-500",
  stopping: "bg-orange-500 animate-pulse",
  error: "bg-red-500",
};

export const STATUS_BADGE: Record<Status, string> = {
  stopped: "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300",
  starting: "bg-orange-100 text-orange-800 dark:bg-orange-950 dark:text-orange-300",
  running: "bg-green-100 text-green-800 dark:bg-green-950 dark:text-green-300",
  stopping: "bg-orange-100 text-orange-800 dark:bg-orange-950 dark:text-orange-300",
  error: "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300",
};

export const HEALTH_LABEL: Record<HealthState, string> = {
  unknown: "Disponibilité inconnue",
  healthy: "Opérationnel",
  unhealthy: "Ne répond pas",
};

export const LEVEL_LABEL: Record<LogLevel, string> = {
  debug: "Débogage",
  info: "Info",
  warn: "Avertissement",
  error: "Erreur",
};

export const LEVEL_CLASS: Record<LogLevel, string> = {
  debug: "text-slate-400",
  info: "text-slate-700 dark:text-slate-200",
  warn: "text-amber-600 dark:text-amber-400",
  error: "text-red-600 dark:text-red-400",
};

export const KIND_LABEL = {
  fourd: "4D",
  nginx: "Nginx",
  node: "Node.js",
  postgres: "PostgreSQL",
} as const;

export const PROFILE_LABEL: Record<string, string> = {
  developpement: "Développement",
  test: "Test",
  production: "Production",
};

export function parsePort(v: string): number | null {
  const t = v.trim();
  if (!t) return null;
  const n = Number(t);
  if (!Number.isInteger(n) || n < 1 || n > 65535) return null;
  return n;
}
