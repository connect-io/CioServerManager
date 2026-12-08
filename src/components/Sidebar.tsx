import { Activity, History, LayoutDashboard, Network, Plus, ScrollText, Settings, Server } from "lucide-react";
import type { ReactNode } from "react";
import { useStore, type Route } from "../lib/store";
import { PROFILE_LABEL } from "../lib/format";
import { StatusDot } from "./Status";

function Item({ active, onClick, icon, children, right }: { active: boolean; onClick: () => void; icon: ReactNode; children: ReactNode; right?: ReactNode }) {
  return (
    <button
      onClick={onClick}
      className={`flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-sm ${
        active ? "bg-blue-600/10 font-medium text-blue-700 dark:bg-blue-500/15 dark:text-blue-300" : "text-slate-600 hover:bg-slate-200/60 dark:text-slate-300 dark:hover:bg-slate-800"
      }`}
    >
      <span className="shrink-0">{icon}</span>
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {right}
    </button>
  );
}

export function Sidebar() {
  const { route, navigate, overview, config, update } = useStore();
  const is = (p: Route["page"]) => route.page === p;
  const services = (overview?.services ?? []).filter((s) => s.moduleEnabled).sort((a, b) => a.startOrder - b.startOrder || a.name.localeCompare(b.name));
  const t = overview?.totals;
  const eventsErrors = overview?.totals.errors ?? 0;

  return (
    <aside className="flex h-full w-60 shrink-0 flex-col border-r border-slate-200 bg-slate-100/70 dark:border-slate-800 dark:bg-slate-900/60">
      <div className="flex items-center gap-2 px-4 pb-3 pt-4">
        <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-gradient-to-br from-blue-600 to-teal-700 text-white">
          <Server className="h-4 w-4" />
        </div>
        <div className="min-w-0">
          <div className="truncate text-sm font-semibold">CIO Server Manager</div>
          {config && <div className="muted text-xs">Profil : {PROFILE_LABEL[config.activeProfile] ?? config.activeProfile}</div>}
        </div>
      </div>
      <nav className="space-y-0.5 px-2">
        <Item active={is("dashboard")} onClick={() => navigate({ page: "dashboard" })} icon={<LayoutDashboard className="h-4 w-4" />} right={t && <span className="muted text-xs">{t.running}/{t.total}</span>}>
          Tableau de bord
        </Item>
        <Item active={is("logs")} onClick={() => navigate({ page: "logs" })} icon={<ScrollText className="h-4 w-4" />}>
          Console de logs
        </Item>
        <Item
          active={is("ports")}
          onClick={() => navigate({ page: "ports" })}
          icon={<Network className="h-4 w-4" />}
          right={overview && overview.conflicts.length > 0 ? <span className="rounded-full bg-red-500 px-1.5 text-[10px] font-semibold text-white">{overview.conflicts.length}</span> : undefined}
        >
          Moniteur de ports
        </Item>
        <Item active={is("events")} onClick={() => navigate({ page: "events" })} icon={<History className="h-4 w-4" />} right={eventsErrors > 0 ? <span className="h-2 w-2 rounded-full bg-red-500" /> : undefined}>
          Historique
        </Item>
        <Item
          active={is("settings")}
          onClick={() => navigate({ page: "settings" })}
          icon={<Settings className="h-4 w-4" />}
          right={update ? <span className="rounded-full bg-blue-600 px-1.5 text-[10px] font-semibold text-white" title={`Version ${update.version} disponible`}>MàJ</span> : undefined}
        >
          Paramètres
        </Item>
      </nav>
      <div className="mt-4 flex items-center justify-between px-4 pb-1">
        <span className="text-[11px] font-semibold uppercase tracking-wide text-slate-500">Services</span>
        <button className="btn btn-ghost btn-sm" title="Ajouter un service" onClick={() => navigate({ page: "edit", id: null })}>
          <Plus className="h-3.5 w-3.5" />
        </button>
      </div>
      <div className="min-h-0 flex-1 space-y-0.5 overflow-auto px-2 pb-2">
        {services.map((s) => (
          <Item
            key={s.id}
            active={(route.page === "service" || route.page === "edit") && "id" in route && route.id === s.id}
            onClick={() => navigate({ page: "service", id: s.id })}
            icon={<StatusDot status={s.status} />}
            right={<span className="text-[10px] uppercase text-slate-400">{s.kindLabel.replace("4D monoposte", "4D mono").replace("4D Server", "4D srv")}</span>}
          >
            <span className={s.enabled ? "" : "line-through opacity-60"}>{s.name}</span>
          </Item>
        ))}
        {services.length === 0 && <p className="muted px-2.5 py-2 text-xs">Aucun service configuré.</p>}
      </div>
      {t && (
        <div className="border-t border-slate-200 px-4 py-3 text-xs dark:border-slate-800">
          <div className="flex items-center gap-1.5 font-medium text-slate-600 dark:text-slate-300">
            <Activity className="h-3.5 w-3.5" /> Services administrés
          </div>
          <div className="muted mt-1 flex justify-between">
            <span>CPU {t.cpu.toLocaleString("fr-FR", { maximumFractionDigits: 1 })} %</span>
            <span>RAM {(t.memory / 1024 / 1024).toLocaleString("fr-FR", { maximumFractionDigits: 0 })} Mo</span>
          </div>
        </div>
      )}
    </aside>
  );
}
