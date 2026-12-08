import { AlertTriangle, Cpu, LayoutGrid, List, MemoryStick, Play, Plus, RotateCw, Server, ShieldAlert, Square } from "lucide-react";
import { useState } from "react";
import { api } from "../api/client";
import type { PortState, ServiceView } from "../api/types";
import { ServiceActions } from "../components/ServiceActions";
import { HealthBadge, StatusBadge } from "../components/Status";
import { AsyncButton, Card, ConfirmDialog, EmptyState, PageHeader } from "../components/ui";
import { formatBytes, formatDateTime, formatDuration, formatPercent } from "../lib/format";
import { useStore } from "../lib/store";

export function PortChip({ p }: { p: PortState }) {
  const cls = p.ownedByService
    ? "border-green-300 bg-green-50 text-green-800 dark:border-green-900 dark:bg-green-950 dark:text-green-300"
    : p.open
      ? "border-red-300 bg-red-50 text-red-800 dark:border-red-900 dark:bg-red-950 dark:text-red-300"
      : "border-slate-200 bg-slate-50 text-slate-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-400";
  const title = p.ownedByService
    ? `${p.label} : ouvert par le service`
    : p.open
      ? `${p.label} : occupé par ${p.ownerName ?? "?"} (PID ${p.ownerPid ?? "?"})`
      : `${p.label} : non ouvert`;
  return (
    <span title={title} className={`inline-flex items-center rounded border px-1.5 py-px font-mono text-[11px] ${cls}`}>
      {p.port}
    </span>
  );
}

function Metric({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div className="min-w-0">
      <div className="text-[11px] uppercase tracking-wide text-slate-400">{label}</div>
      <div className="truncate text-sm font-medium">{value}</div>
    </div>
  );
}

function ServiceCard({ s }: { s: ServiceView }) {
  const { navigate } = useStore();
  const extraOpen = s.openPorts.filter((o) => !s.configuredPorts.some((c) => c.port === o.port));
  return (
    <Card className={`flex flex-col p-4 transition-shadow hover:shadow-md ${!s.enabled ? "opacity-60" : ""}`}>
      <div className="flex cursor-pointer items-start justify-between gap-2" onClick={() => navigate({ page: "service", id: s.id })}>
        <div className="min-w-0">
          <div className="truncate font-semibold">{s.name}</div>
          <div className="muted text-xs">
            {s.kindLabel}
            {s.external && <span className="ml-1.5 rounded bg-blue-100 px-1 text-[10px] font-medium text-blue-800 dark:bg-blue-950 dark:text-blue-300">démarré hors application</span>}
          </div>
        </div>
        <StatusBadge status={s.status} />
      </div>
      <div className="mt-1 min-h-[18px]">
        <HealthBadge s={s} />
      </div>
      <div className="mt-3 grid grid-cols-3 gap-x-3 gap-y-2.5">
        <Metric label="PID" value={<span className="font-mono">{s.pid ?? "—"}{s.processCount > 1 && <span className="muted text-xs"> +{s.processCount - 1}</span>}</span>} />
        <Metric label="CPU" value={s.pid ? formatPercent(s.cpu) : "—"} />
        <Metric label="RAM" value={s.pid ? formatBytes(s.memory) : "—"} />
        <Metric label="Disponibilité" value={formatDuration(s.uptimeSecs)} />
        <Metric label="Écoute" value={<span className="font-mono text-xs">{s.listenIps.length ? s.listenIps.join(", ") : "—"}</span>} />
        <Metric label="Dernier démarrage" value={<span className="text-xs">{formatDateTime(s.lastStartedAt)}</span>} />
      </div>
      <div className="mt-3 flex flex-wrap items-center gap-1">
        <span className="mr-1 text-[11px] uppercase tracking-wide text-slate-400">Ports</span>
        {s.configuredPorts.map((p) => (
          <PortChip key={`${p.label}${p.port}`} p={p} />
        ))}
        {extraOpen.map((o) => (
          <span key={`o${o.ip}${o.port}`} title="Port ouvert non configuré" className="inline-flex rounded border border-blue-300 bg-blue-50 px-1.5 py-px font-mono text-[11px] text-blue-800 dark:border-blue-900 dark:bg-blue-950 dark:text-blue-300">
            {o.port}
          </span>
        ))}
        {s.configuredPorts.length === 0 && extraOpen.length === 0 && <span className="muted text-xs">—</span>}
      </div>
      {s.lastError && s.status === "error" && (
        <div className="mt-3 line-clamp-3 rounded-lg bg-red-50 px-2 py-1.5 text-xs text-red-800 dark:bg-red-950/60 dark:text-red-300" title={s.lastError}>
          {s.lastError}
        </div>
      )}
      {s.unverified.length > 0 && !s.pid && (
        <div className="mt-3 flex gap-1.5 rounded-lg bg-amber-50 px-2 py-1.5 text-xs text-amber-800 dark:bg-amber-950/50 dark:text-amber-300">
          <ShieldAlert className="h-3.5 w-3.5 shrink-0" />
          {s.unverified.length} processus similaire(s) non identifié(s) avec certitude (non administrés).
        </div>
      )}
      <div className="mt-auto pt-4">
        <ServiceActions s={s} compact />
      </div>
    </Card>
  );
}

function ServiceTable({ services }: { services: ServiceView[] }) {
  const { navigate } = useStore();
  return (
    <Card className="overflow-x-auto">
      <table className="w-full text-sm">
        <thead className="border-b border-slate-200 text-left text-[11px] uppercase tracking-wide text-slate-500 dark:border-slate-800">
          <tr>
            <th className="px-3 py-2">Service</th>
            <th className="px-3 py-2">Statut</th>
            <th className="px-3 py-2">PID</th>
            <th className="px-3 py-2">Ports</th>
            <th className="px-3 py-2">IP</th>
            <th className="px-3 py-2">Durée</th>
            <th className="px-3 py-2 text-right">CPU</th>
            <th className="px-3 py-2 text-right">RAM</th>
            <th className="px-3 py-2">Démarré le</th>
            <th className="px-3 py-2">Actions</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
          {services.map((s) => (
            <tr key={s.id} className={`cursor-pointer hover:bg-slate-50 dark:hover:bg-slate-800/40 ${!s.enabled ? "opacity-60" : ""}`} onClick={() => navigate({ page: "service", id: s.id })}>
              <td className="px-3 py-2">
                <div className="font-medium">{s.name}</div>
                <div className="muted text-xs">{s.kindLabel}{s.external ? " · externe" : ""}</div>
              </td>
              <td className="px-3 py-2">
                <StatusBadge status={s.status} />
                <div className="mt-0.5">
                  <HealthBadge s={s} />
                </div>
              </td>
              <td className="px-3 py-2 font-mono">{s.pid ?? "—"}</td>
              <td className="px-3 py-2">
                <div className="flex flex-wrap gap-1">
                  {s.configuredPorts.map((p) => (
                    <PortChip key={`${p.label}${p.port}`} p={p} />
                  ))}
                </div>
              </td>
              <td className="px-3 py-2 font-mono text-xs">{s.listenIps.join(", ") || "—"}</td>
              <td className="px-3 py-2">{formatDuration(s.uptimeSecs)}</td>
              <td className="px-3 py-2 text-right">{s.pid ? formatPercent(s.cpu) : "—"}</td>
              <td className="px-3 py-2 text-right">{s.pid ? formatBytes(s.memory) : "—"}</td>
              <td className="px-3 py-2 text-xs">{formatDateTime(s.lastStartedAt)}</td>
              <td className="px-3 py-2">
                <ServiceActions s={s} compact />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </Card>
  );
}

function Stat({ icon, label, value, sub, tone }: { icon: React.ReactNode; label: string; value: React.ReactNode; sub?: React.ReactNode; tone?: string }) {
  return (
    <Card className="flex items-center gap-3 p-4">
      <div className={`flex h-10 w-10 items-center justify-center rounded-lg ${tone ?? "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300"}`}>{icon}</div>
      <div className="min-w-0">
        <div className="muted text-xs">{label}</div>
        <div className="text-lg font-semibold leading-tight">{value}</div>
        {sub && <div className="muted text-xs">{sub}</div>}
      </div>
    </Card>
  );
}

export function Dashboard() {
  const { overview, run, navigate } = useStore();
  const [view, setView] = useState<"cards" | "table">(() => (localStorage.getItem("usm.view") as "cards" | "table") || "cards");
  const [confirmStop, setConfirmStop] = useState<null | "stop" | "restart">(null);
  if (!overview) return null;
  const services = overview.services.filter((s) => s.moduleEnabled).sort((a, b) => a.startOrder - b.startOrder || a.name.localeCompare(b.name));
  const t = overview.totals;
  const setV = (v: "cards" | "table") => {
    setView(v);
    try {
      localStorage.setItem("usm.view", v);
    } catch {
      /* stockage indisponible */
    }
  };

  return (
    <div>
      <PageHeader
        title="Tableau de bord"
        subtitle={`Mis à jour à ${new Date(overview.updatedAt).toLocaleTimeString("fr-FR")}`}
        actions={
          <>
            <AsyncButton variant="success" icon={<Play className="h-4 w-4" />} onClick={() => run(() => api.startAll(), "Démarrage de tous les services activés")}>
              Tout démarrer
            </AsyncButton>
            <button className="btn btn-default" onClick={() => setConfirmStop("stop")}>
              <Square className="h-4 w-4" /> Tout arrêter
            </button>
            <button className="btn btn-default" onClick={() => setConfirmStop("restart")}>
              <RotateCw className="h-4 w-4" /> Tout redémarrer
            </button>
            <div className="ml-1 flex rounded-lg border border-slate-200 p-0.5 dark:border-slate-700">
              <button className={`btn btn-sm ${view === "cards" ? "btn-default" : "btn-ghost"} border-0`} onClick={() => setV("cards")} title="Cartes">
                <LayoutGrid className="h-3.5 w-3.5" />
              </button>
              <button className={`btn btn-sm ${view === "table" ? "btn-default" : "btn-ghost"} border-0`} onClick={() => setV("table")} title="Tableau">
                <List className="h-3.5 w-3.5" />
              </button>
            </div>
          </>
        }
      />

      <div className="mb-5 grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat icon={<Server className="h-5 w-5" />} label="Services démarrés" value={`${t.running} / ${t.total}`} sub={`${t.operational} opérationnel(s)`} tone="bg-green-100 text-green-700 dark:bg-green-950 dark:text-green-400" />
        <Stat icon={<AlertTriangle className="h-5 w-5" />} label="En erreur" value={t.errors} sub={`${overview.conflicts.length} conflit(s) de ports`} tone={t.errors || overview.conflicts.length ? "bg-red-100 text-red-700 dark:bg-red-950 dark:text-red-400" : undefined} />
        <Stat icon={<Cpu className="h-5 w-5" />} label="CPU des services" value={formatPercent(t.cpu)} sub={`${t.cpuCount} cœur(s) logique(s)`} tone="bg-blue-100 text-blue-700 dark:bg-blue-950 dark:text-blue-400" />
        <Stat icon={<MemoryStick className="h-5 w-5" />} label="RAM des services" value={formatBytes(t.memory)} sub={`sur ${formatBytes(t.machineMemory)}`} tone="bg-violet-100 text-violet-700 dark:bg-violet-950 dark:text-violet-400" />
      </div>

      {overview.conflicts.length > 0 && (
        <Card className="mb-5 border-red-200 bg-red-50/60 p-3 dark:border-red-900 dark:bg-red-950/30">
          <div className="mb-1 flex items-center gap-2 text-sm font-medium text-red-800 dark:text-red-300">
            <AlertTriangle className="h-4 w-4" /> Conflits de ports détectés
          </div>
          <ul className="space-y-0.5 text-sm text-red-800 dark:text-red-300">
            {overview.conflicts.map((c, i) => (
              <li key={i}>
                Port <span className="font-mono font-semibold">{c.port}</span> —{" "}
                {c.kind === "duplicate"
                  ? `configuré pour plusieurs services : ${c.services.join(", ")}`
                  : `attendu par ${c.services.join(", ")} mais occupé par ${c.ownerName ?? "un processus inconnu"} (PID ${c.ownerPid ?? "?"})`}
              </li>
            ))}
          </ul>
        </Card>
      )}

      {services.length === 0 ? (
        <Card>
          <EmptyState icon={<Server className="h-10 w-10" />} title="Aucun service configuré">
            Ajoutez une instance 4D Server, Nginx, une application Node.js ou PostgreSQL pour commencer.
            <div className="mt-4">
              <button className="btn btn-primary" onClick={() => navigate({ page: "edit", id: null })}>
                <Plus className="h-4 w-4" /> Ajouter un service
              </button>
            </div>
          </EmptyState>
        </Card>
      ) : view === "cards" ? (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2 2xl:grid-cols-3">
          {services.map((s) => (
            <ServiceCard key={s.id} s={s} />
          ))}
        </div>
      ) : (
        <ServiceTable services={services} />
      )}

      {confirmStop && (
        <ConfirmDialog
          title={confirmStop === "stop" ? "Arrêter tous les services" : "Redémarrer tous les services"}
          confirmLabel={confirmStop === "stop" ? "Tout arrêter" : "Tout redémarrer"}
          danger={confirmStop === "stop"}
          message={<p>Les services activés et identifiés avec certitude seront arrêtés proprement, dans l'ordre inverse des dépendances.</p>}
          onCancel={() => setConfirmStop(null)}
          onConfirm={() => {
            const a = confirmStop;
            setConfirmStop(null);
            run(() => (a === "stop" ? api.stopAll() : api.restartAll()), a === "stop" ? "Arrêt groupé lancé" : "Redémarrage groupé lancé");
          }}
        />
      )}
    </div>
  );
}
