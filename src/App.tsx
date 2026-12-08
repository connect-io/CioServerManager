import { useEffect } from "react";
import { Sidebar } from "./components/Sidebar";
import { Spinner, Toasts } from "./components/ui";
import { useStore } from "./lib/store";
import { Dashboard } from "./pages/Dashboard";
import { EventsPage, LogsPage, PortsPage } from "./pages/OtherPages";
import { ServiceEditor } from "./pages/ServiceEditor";
import { ServicePage } from "./pages/ServicePage";
import { Settings } from "./pages/Settings";

function useTheme() {
  const { config } = useStore();
  const theme = config?.general.theme ?? "system";
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const dark = theme === "dark" || (theme === "system" && mq.matches);
      document.documentElement.classList.toggle("dark", dark);
      document.documentElement.style.colorScheme = dark ? "dark" : "light";
    };
    apply();
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [theme]);
}

export default function App() {
  const { route, overview, config } = useStore();
  useTheme();

  if (!overview || !config) {
    return (
      <div className="flex h-full items-center justify-center gap-2 text-slate-500">
        <Spinner /> Chargement…
      </div>
    );
  }

  const fullHeight = route.page === "logs" || (route.page === "service" && route.tab === "logs");
  return (
    <div className="flex h-full">
      <Sidebar />
      <main className={`min-w-0 flex-1 ${fullHeight ? "flex flex-col overflow-hidden" : "overflow-auto"} px-6 py-5`}>
        {route.page === "dashboard" && <Dashboard />}
        {route.page === "service" && <ServicePage key={route.id} id={route.id} tab={route.tab} />}
        {route.page === "edit" && <ServiceEditor key={route.id ?? "new"} id={route.id} />}
        {route.page === "logs" && <LogsPage serviceId={route.serviceId} />}
        {route.page === "ports" && <PortsPage />}
        {route.page === "events" && <EventsPage />}
        {route.page === "settings" && <Settings />}
      </main>
      <Toasts />
    </div>
  );
}
