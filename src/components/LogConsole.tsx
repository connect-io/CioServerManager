import { save } from "@tauri-apps/plugin-dialog";
import { ArrowDownToLine, Copy, Download, Eraser, Pause, Play, RefreshCcw, Search } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, events } from "../api/client";
import type { LogFilter, LogLevel, LogLine } from "../api/types";
import { formatTime, LEVEL_CLASS, LEVEL_LABEL } from "../lib/format";
import { useStore } from "../lib/store";

const MAX_LINES = 5000;

export function filterLines(lines: LogLine[], f: { services: string[]; minLevel: LogLevel | ""; search: string }): LogLine[] {
  const order: LogLevel[] = ["debug", "info", "warn", "error"];
  const min = f.minLevel ? order.indexOf(f.minLevel) : -1;
  const q = f.search.trim().toLowerCase();
  return lines.filter(
    (l) =>
      (f.services.length === 0 || f.services.includes(l.serviceId)) &&
      (min < 0 || order.indexOf(l.level) >= min) &&
      (!q || l.text.toLowerCase().includes(q) || l.source.toLowerCase().includes(q)),
  );
}

/** Console de logs en temps réel : filtres, recherche, pause, copie, export, rotation. */
export function LogConsole({ serviceId, height = "h-full" }: { serviceId?: string; height?: string }) {
  const { overview, run, toast } = useStore();
  const [lines, setLines] = useState<LogLine[]>([]);
  const [services, setServices] = useState<string[]>(serviceId ? [serviceId] : []);
  const [minLevel, setMinLevel] = useState<LogLevel | "">("");
  const [search, setSearch] = useState("");
  const [paused, setPaused] = useState(false);
  const [follow, setFollow] = useState(true);
  const pausedRef = useRef(false);
  const buffer = useRef<LogLine[]>([]);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => setServices(serviceId ? [serviceId] : []), [serviceId]);
  pausedRef.current = paused;

  const load = useCallback(async () => {
    const f: LogFilter = { serviceIds: serviceId ? [serviceId] : [], limit: MAX_LINES };
    setLines(await api.getLogs(f));
  }, [serviceId]);

  useEffect(() => {
    load();
    let un: (() => void) | undefined;
    events
      .onLogs((batch) => {
        const relevant = serviceId ? batch.filter((l) => l.serviceId === serviceId) : batch;
        if (!relevant.length) return;
        if (pausedRef.current) {
          buffer.current.push(...relevant);
          return;
        }
        setLines((prev) => {
          const next = prev.concat(relevant);
          return next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
        });
      })
      .then((u) => (un = u));
    return () => un?.();
  }, [serviceId, load]);

  // Reprise : on ajoute les lignes reçues pendant la pause.
  useEffect(() => {
    if (!paused && buffer.current.length) {
      const pending = buffer.current;
      buffer.current = [];
      setLines((prev) => prev.concat(pending).slice(-MAX_LINES));
    }
  }, [paused]);

  const visible = useMemo(() => filterLines(lines, { services, minLevel, search }), [lines, services, minLevel, search]);

  useEffect(() => {
    if (follow && !paused && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [visible, follow, paused]);

  const names = useMemo(() => Object.fromEntries((overview?.services ?? []).map((s) => [s.id, s.name])), [overview]);
  const asText = () => visible.map((l) => `${l.ts} [${l.level.toUpperCase()}] ${names[l.serviceId] ?? l.serviceId} (${l.source}) ${l.text}`).join("\n");

  return (
    <div className={`card flex min-h-0 flex-col overflow-hidden ${height}`}>
      <div className="flex flex-wrap items-center gap-2 border-b border-slate-200 p-2 dark:border-slate-800">
        {!serviceId && (
          <select className="input w-48" value={services[0] ?? ""} onChange={(e) => setServices(e.target.value ? [e.target.value] : [])} aria-label="Filtrer par service">
            <option value="">Tous les services</option>
            {(overview?.services ?? []).map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </select>
        )}
        <select className="input w-40" value={minLevel} onChange={(e) => setMinLevel(e.target.value as LogLevel | "")} aria-label="Niveau minimal">
          <option value="">Tous niveaux</option>
          <option value="info">Info et plus</option>
          <option value="warn">Avertissements et erreurs</option>
          <option value="error">Erreurs uniquement</option>
        </select>
        <div className="relative min-w-[180px] flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-2 h-4 w-4 text-slate-400" />
          <input className="input pl-8" placeholder="Rechercher…" value={search} onChange={(e) => setSearch(e.target.value)} />
        </div>
        <div className="flex items-center gap-1">
          <button className={`btn btn-sm ${paused ? "btn-primary" : "btn-default"}`} onClick={() => setPaused(!paused)} title={paused ? "Reprendre le défilement" : "Mettre en pause"}>
            {paused ? <Play className="h-3.5 w-3.5" /> : <Pause className="h-3.5 w-3.5" />}
            {paused ? `Reprendre${buffer.current.length ? ` (${buffer.current.length})` : ""}` : "Pause"}
          </button>
          <button className={`btn btn-sm ${follow ? "btn-default" : "btn-ghost"}`} onClick={() => setFollow(!follow)} title="Suivre les nouvelles lignes">
            <ArrowDownToLine className="h-3.5 w-3.5" />
          </button>
          <button
            className="btn btn-default btn-sm"
            title="Copier les lignes affichées"
            onClick={async () => {
              await navigator.clipboard.writeText(asText());
              toast("success", `${visible.length} ligne(s) copiée(s)`);
            }}
          >
            <Copy className="h-3.5 w-3.5" />
          </button>
          <button
            className="btn btn-default btn-sm"
            title="Exporter les logs"
            onClick={async () => {
              const path = await save({ defaultPath: `logs-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-")}.log`, filters: [{ name: "Logs", extensions: ["log", "txt"] }] });
              if (path) {
                const n = await run(() => api.exportLogs(path, { serviceIds: services, minLevel: minLevel || null, search }));
                if (n != null) toast("success", `${n} ligne(s) exportée(s)`);
              }
            }}
          >
            <Download className="h-3.5 w-3.5" />
          </button>
          <button
            className="btn btn-default btn-sm"
            title="Rotation des fichiers de logs capturés"
            onClick={async () => {
              const n = await run(() => api.rotateLogs(serviceId ?? (services[0] || null)));
              if (n != null) toast("info", n ? `${n} fichier(s) archivé(s)` : "Aucun fichier à archiver");
            }}
          >
            <RefreshCcw className="h-3.5 w-3.5" />
          </button>
          <button
            className="btn btn-default btn-sm"
            title="Vider l'affichage"
            onClick={async () => {
              await run(() => api.clearLogs(serviceId ?? (services[0] || null)));
              setLines(serviceId || services[0] ? lines.filter((l) => l.serviceId !== (serviceId ?? services[0])) : []);
            }}
          >
            <Eraser className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
      <div
        ref={box}
        onScroll={(e) => {
          const el = e.currentTarget;
          const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 30;
          if (!atBottom && follow) setFollow(false);
          if (atBottom && !follow) setFollow(true);
        }}
        className="min-h-0 flex-1 overflow-auto bg-slate-50 px-2 py-1.5 font-mono text-[12px] leading-[1.45] dark:bg-slate-950"
      >
        {visible.length === 0 && <div className="muted p-4 text-center font-sans text-sm">Aucune ligne de log.</div>}
        {visible.map((l) => (
          <div key={l.seq} className={`flex gap-2 whitespace-pre-wrap break-all ${LEVEL_CLASS[l.level]} ${l.level === "error" ? "bg-red-500/5" : ""}`}>
            <span className="shrink-0 select-none text-slate-400">{formatTime(l.ts)}</span>
            <span className={`w-12 shrink-0 select-none text-[10px] font-semibold uppercase leading-[18px]`} title={LEVEL_LABEL[l.level]}>
              {l.level === "warn" ? "avert" : l.level}
            </span>
            {!serviceId && <span className="max-w-[140px] shrink-0 truncate text-blue-700 dark:text-blue-400">{names[l.serviceId] ?? l.serviceId}</span>}
            <span className="shrink-0 text-slate-400">{l.source}</span>
            <span className="min-w-0">{l.text}</span>
          </div>
        ))}
      </div>
      <div className="muted flex justify-between border-t border-slate-200 px-3 py-1 text-[11px] dark:border-slate-800">
        <span>
          {visible.length} ligne(s) affichée(s) sur {lines.length}
        </span>
        <span>{paused ? "En pause" : follow ? "Défilement automatique" : "Défilement manuel"}</span>
      </div>
    </div>
  );
}
