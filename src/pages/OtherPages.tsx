import { AlertTriangle, CheckCircle2, Info, Network, RefreshCw, Search, Trash2, XCircle } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { api } from "../api/client";
import type { AppEvent, PortEntry } from "../api/types";
import { LogConsole } from "../components/LogConsole";
import { AsyncButton, Card, ConfirmDialog, EmptyState, PageHeader } from "../components/ui";
import { formatDateTime } from "../lib/format";
import { useStore } from "../lib/store";

export function LogsPage({ serviceId }: { serviceId?: string }) {
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader title="Console de logs" subtitle="Sorties standard capturées et fichiers de logs des services, en temps réel." />
      <div className="min-h-0 flex-1">
        <LogConsole serviceId={serviceId} />
      </div>
    </div>
  );
}

export function PortsPage() {
  const { overview, run, navigate } = useStore();
  const [ports, setPorts] = useState<PortEntry[]>([]);
  const [filter, setFilter] = useState("");
  const [onlyManaged, setOnlyManaged] = useState(false);
  const [lookup, setLookup] = useState("");
  const [lookupResult, setLookupResult] = useState<PortEntry[] | null>(null);

  const load = useCallback(async () => {
    const p = await run(() => api.listPorts());
    if (p) setPorts(p);
  }, [run]);
  useEffect(() => {
    load();
    const t = setInterval(load, 5000);
    return () => clearInterval(t);
  }, [load]);

  const rows = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return ports.filter(
      (p) =>
        (!onlyManaged || p.serviceId || p.configuredBy.length) &&
        (!q || String(p.port).includes(q) || (p.processName ?? "").toLowerCase().includes(q) || (p.serviceName ?? "").toLowerCase().includes(q) || String(p.pid ?? "").includes(q)),
    );
  }, [ports, filter, onlyManaged]);

  return (
    <div>
      <PageHeader
        title="Moniteur de ports"
        subtitle="Sockets TCP en écoute sur cette machine et processus propriétaires."
        actions={
          <AsyncButton icon={<RefreshCw className="h-4 w-4" />} onClick={load}>
            Actualiser
          </AsyncButton>
        }
      />
      {overview && overview.conflicts.length > 0 && (
        <Card className="mb-4 border-red-200 p-3 dark:border-red-900">
          <div className="mb-1 flex items-center gap-2 text-sm font-medium text-red-700 dark:text-red-400">
            <AlertTriangle className="h-4 w-4" /> Conflits
          </div>
          <ul className="text-sm">
            {overview.conflicts.map((c, i) => (
              <li key={i}>
                <span className="font-mono font-semibold">{c.port}</span> —{" "}
                {c.kind === "duplicate" ? `configuré par : ${c.services.join(", ")}` : `requis par ${c.services.join(", ")}, occupé par ${c.ownerName ?? "?"} (PID ${c.ownerPid ?? "?"})`}
              </li>
            ))}
          </ul>
        </Card>
      )}
      <Card className="mb-4 p-3">
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            const n = Number(lookup);
            if (!Number.isInteger(n) || n < 1 || n > 65535) return;
            const r = await run(() => api.checkPort(n));
            if (r) setLookupResult(r);
          }}
        >
          <span className="text-sm font-medium">Quel processus occupe le port</span>
          <input className="input w-28 font-mono" value={lookup} onChange={(e) => setLookup(e.target.value)} placeholder="8080" inputMode="numeric" />
          <button className="btn btn-primary" type="submit">
            Identifier
          </button>
          {lookupResult &&
            (lookupResult.length === 0 ? (
              <span className="flex items-center gap-1 text-sm text-green-700 dark:text-green-400">
                <CheckCircle2 className="h-4 w-4" /> Port {lookup} libre
              </span>
            ) : (
              <span className="text-sm">
                Port {lookup} : {lookupResult.map((r) => `${r.processName ?? "?"} (PID ${r.pid ?? "?"}) sur ${r.ip}${r.serviceName ? ` — service « ${r.serviceName} »` : ""}`).join(" ; ")}
              </span>
            ))}
        </form>
      </Card>
      <Card className="overflow-hidden">
        <div className="flex flex-wrap items-center gap-2 border-b border-slate-200 p-2 dark:border-slate-800">
          <div className="relative w-72">
            <Search className="pointer-events-none absolute left-2.5 top-2 h-4 w-4 text-slate-400" />
            <input className="input pl-8" placeholder="Port, processus, PID, service…" value={filter} onChange={(e) => setFilter(e.target.value)} />
          </div>
          <label className="flex items-center gap-1.5 text-sm">
            <input type="checkbox" checked={onlyManaged} onChange={(e) => setOnlyManaged(e.target.checked)} /> Services administrés uniquement
          </label>
          <span className="muted ml-auto text-xs">{rows.length} socket(s)</span>
        </div>
        {rows.length === 0 ? (
          <EmptyState icon={<Network className="h-8 w-8" />} title="Aucun port" />
        ) : (
          <div className="max-h-[calc(100vh-330px)] overflow-auto">
            <table className="w-full text-sm">
              <thead className="sticky top-0 bg-white text-left text-[11px] uppercase tracking-wide text-slate-500 dark:bg-slate-900">
                <tr>
                  <th className="px-3 py-2">Port</th>
                  <th className="px-3 py-2">Adresse</th>
                  <th className="px-3 py-2">PID</th>
                  <th className="px-3 py-2">Processus</th>
                  <th className="px-3 py-2">Service</th>
                  <th className="px-3 py-2">Configuré par</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                {rows.map((p, i) => {
                  const conflict = p.configuredBy.length > 0 && !p.serviceId;
                  return (
                    <tr key={i} className={conflict ? "bg-red-50/60 dark:bg-red-950/30" : ""}>
                      <td className="px-3 py-1.5 font-mono font-semibold">{p.port}</td>
                      <td className="px-3 py-1.5 font-mono text-xs">{p.ip}</td>
                      <td className="px-3 py-1.5 font-mono">{p.pid ?? "—"}</td>
                      <td className="px-3 py-1.5">
                        <div>{p.processName ?? "—"}</div>
                        {p.processPath && <div className="muted max-w-md truncate font-mono text-[11px]" title={p.processPath}>{p.processPath}</div>}
                      </td>
                      <td className="px-3 py-1.5">
                        {p.serviceId ? (
                          <button className="text-blue-700 hover:underline dark:text-blue-400" onClick={() => navigate({ page: "service", id: p.serviceId! })}>
                            {p.serviceName}
                          </button>
                        ) : (
                          "—"
                        )}
                      </td>
                      <td className="px-3 py-1.5 text-xs">
                        {p.configuredBy.join(", ") || "—"}
                        {conflict && <span className="ml-1 font-medium text-red-700 dark:text-red-400">(conflit)</span>}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </div>
  );
}

const EVENT_ICON = {
  info: <Info className="h-4 w-4 text-blue-500" />,
  success: <CheckCircle2 className="h-4 w-4 text-green-600" />,
  warn: <AlertTriangle className="h-4 w-4 text-amber-500" />,
  error: <XCircle className="h-4 w-4 text-red-600" />,
};

export function EventsPage() {
  const { events, run, refreshEvents, navigate } = useStore();
  const [level, setLevel] = useState<"" | AppEvent["level"]>("");
  const [q, setQ] = useState("");
  const [confirm, setConfirm] = useState(false);
  const list = useMemo(
    () =>
      [...events]
        .reverse()
        .filter((e) => (!level || e.level === level) && (!q || (e.message + (e.serviceName ?? "")).toLowerCase().includes(q.toLowerCase()))),
    [events, level, q],
  );
  return (
    <div>
      <PageHeader
        title="Historique des événements"
        subtitle="Démarrages, arrêts, plantages, détections et changements de configuration."
        actions={
          <button className="btn btn-default" onClick={() => setConfirm(true)}>
            <Trash2 className="h-4 w-4" /> Effacer
          </button>
        }
      />
      <Card className="overflow-hidden">
        <div className="flex flex-wrap gap-2 border-b border-slate-200 p-2 dark:border-slate-800">
          <select className="input w-48" value={level} onChange={(e) => setLevel(e.target.value as typeof level)}>
            <option value="">Tous les niveaux</option>
            <option value="error">Erreurs</option>
            <option value="warn">Avertissements</option>
            <option value="success">Succès</option>
            <option value="info">Informations</option>
          </select>
          <input className="input w-72" placeholder="Rechercher…" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        {list.length === 0 ? (
          <EmptyState icon={<Info className="h-8 w-8" />} title="Aucun événement" />
        ) : (
          <ul className="max-h-[calc(100vh-230px)] divide-y divide-slate-100 overflow-auto dark:divide-slate-800">
            {list.map((e) => (
              <li key={e.seq} className="flex items-start gap-3 px-3 py-2 text-sm">
                <span className="mt-0.5">{EVENT_ICON[e.level] ?? EVENT_ICON.info}</span>
                <span className="muted w-36 shrink-0 text-xs leading-5">{formatDateTime(e.ts)}</span>
                {e.serviceName ? (
                  <button className="w-40 shrink-0 truncate text-left font-medium text-blue-700 hover:underline dark:text-blue-400" onClick={() => e.serviceId && navigate({ page: "service", id: e.serviceId })}>
                    {e.serviceName}
                  </button>
                ) : (
                  <span className="muted w-40 shrink-0">Application</span>
                )}
                <span className="min-w-0 break-words">{e.message}</span>
              </li>
            ))}
          </ul>
        )}
      </Card>
      {confirm && (
        <ConfirmDialog
          title="Effacer l'historique"
          confirmLabel="Effacer"
          danger
          message="L'historique des événements sera définitivement supprimé."
          onCancel={() => setConfirm(false)}
          onConfirm={async () => {
            setConfirm(false);
            await run(() => api.clearEvents(), "Historique effacé");
            refreshEvents();
          }}
        />
      )}
    </div>
  );
}
