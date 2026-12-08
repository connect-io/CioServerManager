import { Activity, CircleSlash, HelpCircle } from "lucide-react";
import type { ServiceView, Status } from "../api/types";
import { HEALTH_LABEL, STATUS_BADGE, STATUS_DOT, STATUS_LABEL } from "../lib/format";

export function StatusDot({ status, className = "h-2.5 w-2.5" }: { status: Status; className?: string }) {
  return <span className={`inline-block shrink-0 rounded-full ${STATUS_DOT[status]} ${className}`} aria-hidden />;
}

export function StatusBadge({ status }: { status: Status }) {
  return (
    <span className={`inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-xs font-medium ${STATUS_BADGE[status]}`}>
      <StatusDot status={status} className="h-2 w-2" />
      {STATUS_LABEL[status]}
    </span>
  );
}

/** « En cours d'exécution » ≠ « opérationnel » : la disponibilité est affichée séparément. */
export function HealthBadge({ s }: { s: ServiceView }) {
  if (!s.pid) return null;
  if (!s.healthConfigured) {
    return (
      <span className="inline-flex items-center gap-1 text-xs text-slate-500" title="Aucune vérification de disponibilité configurée">
        <CircleSlash className="h-3.5 w-3.5" /> Non vérifié
      </span>
    );
  }
  const h = s.health.health;
  const cls = h === "healthy" ? "text-green-700 dark:text-green-400" : h === "unhealthy" ? "text-red-600 dark:text-red-400" : "text-slate-500";
  const Icon = h === "unknown" ? HelpCircle : Activity;
  return (
    <span className={`inline-flex items-center gap-1 text-xs font-medium ${cls}`} title={s.health.detail}>
      <Icon className="h-3.5 w-3.5" />
      {HEALTH_LABEL[h]}
      {s.health.latencyMs != null && h === "healthy" && <span className="font-normal text-slate-500">({s.health.latencyMs} ms)</span>}
    </span>
  );
}
