// État global : vue d'ensemble temps réel, configuration, événements, notifications internes.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, errorText, events } from "../api/client";
import type { AppConfig, AppEvent, Overview, ServiceConfig, UpdateInfo } from "../api/types";

export type Route =
  | { page: "dashboard" }
  | { page: "service"; id: string; tab?: "overview" | "logs" }
  | { page: "edit"; id: string | null; draft?: ServiceConfig }
  | { page: "logs"; serviceId?: string }
  | { page: "ports" }
  | { page: "events" }
  | { page: "settings" };

export interface Toast {
  id: number;
  kind: "info" | "success" | "error" | "warn";
  text: string;
}

interface Store {
  overview: Overview | null;
  config: AppConfig | null;
  events: AppEvent[];
  route: Route;
  navigate: (r: Route) => void;
  toasts: Toast[];
  toast: (kind: Toast["kind"], text: string) => void;
  dismiss: (id: number) => void;
  /** Exécute une action backend et affiche l'erreur éventuelle. */
  run: <T>(fn: () => Promise<T>, success?: string) => Promise<T | undefined>;
  saveConfig: (c: AppConfig) => Promise<AppConfig | undefined>;
  setConfig: (c: AppConfig) => void;
  refreshEvents: () => Promise<void>;
  /** Mise à jour disponible (null : aucune connue). */
  update: UpdateInfo | null;
  setUpdate: (u: UpdateInfo | null) => void;
}

const Ctx = createContext<Store | null>(null);

export function StoreProvider({ children }: { children: ReactNode }) {
  const [overview, setOverview] = useState<Overview | null>(null);
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [eventList, setEvents] = useState<AppEvent[]>([]);
  const [route, setRoute] = useState<Route>({ page: "dashboard" });
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const nextId = useRef(1);

  const dismiss = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);
  const toast = useCallback(
    (kind: Toast["kind"], text: string) => {
      const id = nextId.current++;
      setToasts((t) => [...t.slice(-4), { id, kind, text }]);
      setTimeout(() => dismiss(id), kind === "error" ? 9000 : 4500);
    },
    [dismiss],
  );

  const run = useCallback(
    async <T,>(fn: () => Promise<T>, success?: string) => {
      try {
        const r = await fn();
        if (success) toast("success", success);
        return r;
      } catch (e) {
        toast("error", errorText(e));
        return undefined;
      }
    },
    [toast],
  );

  const refreshEvents = useCallback(async () => {
    const e = await api.getEvents();
    setEvents(e);
  }, []);

  useEffect(() => {
    let alive = true;
    const unlisten: Array<() => void> = [];
    (async () => {
      try {
        const [o, c, e] = await Promise.all([api.getOverview(), api.getConfig(), api.getEvents()]);
        if (!alive) return;
        setOverview(o);
        setConfig(c);
        setEvents(e);
        if (c.general.checkUpdatesOnLaunch) {
          // Silencieux : une absence de réseau ne doit pas gêner l'utilisateur.
          api
            .checkUpdate()
            .then((u) => {
              if (alive && u) setUpdate(u);
            })
            .catch(() => {});
        }
      } catch (e) {
        toast("error", errorText(e));
      }
      unlisten.push(await events.onOverview((o) => setOverview(o)));
      unlisten.push(
        await events.onEvent((ev) => {
          setEvents((list) => [...list.slice(-999), ev]);
        }),
      );
    })();
    return () => {
      alive = false;
      unlisten.forEach((u) => u());
    };
  }, [toast]);

  const saveConfig = useCallback(
    async (c: AppConfig) => {
      const saved = await run(() => api.saveConfig(c));
      if (saved) setConfig(saved);
      return saved;
    },
    [run],
  );

  const value = useMemo<Store>(
    () => ({
      overview,
      config,
      events: eventList,
      route,
      navigate: setRoute,
      toasts,
      toast,
      dismiss,
      run,
      saveConfig,
      setConfig,
      refreshEvents,
      update,
      setUpdate,
    }),
    [overview, config, eventList, route, toasts, toast, dismiss, run, saveConfig, refreshEvents, update],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useStore(): Store {
  const s = useContext(Ctx);
  if (!s) throw new Error("StoreProvider manquant");
  return s;
}

/** Services du profil actif (configuration). */
export function useServices(): ServiceConfig[] {
  const { config } = useStore();
  if (!config) return [];
  return config.profiles[config.activeProfile]?.services ?? [];
}
