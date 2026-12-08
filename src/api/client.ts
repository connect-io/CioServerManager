// Appels typés vers les commandes Rust. Aucune logique système côté interface.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentStatus,
  AppConfig,
  AppEvent,
  AppInfo,
  BackupInfo,
  CommandOutput,
  DbTestResult,
  LogFilter,
  LogLine,
  Overview,
  PortEntry,
  ServiceConfig,
  ServiceDetails,
  ServiceKind,
  Suggestion,
  UpdateInfo,
  UpdateProgress,
  Validation,
} from "./types";

export const api = {
  getOverview: () => invoke<Overview>("get_overview"),
  getConfig: () => invoke<AppConfig>("get_config"),
  saveConfig: (config: AppConfig) => invoke<AppConfig>("save_config", { config }),
  setActiveProfile: (name: string) => invoke<AppConfig>("set_active_profile", { name }),
  listBackups: () => invoke<BackupInfo[]>("list_backups"),
  restoreBackup: (fileName: string) => invoke<AppConfig>("restore_backup", { fileName }),
  importConfig: (path: string) => invoke<AppConfig>("import_config", { path }),
  exportConfig: (path: string) => invoke<void>("export_config", { path }),
  newService: (kind: ServiceKind | "fourd-standalone") => invoke<ServiceConfig>("new_service", { kind }),
  validateService: (service: ServiceConfig) => invoke<Validation>("validate_service", { service }),
  serviceDetails: (id: string) => invoke<ServiceDetails>("service_details", { id }),
  start: (id: string) => invoke<void>("start_service", { id }),
  stop: (id: string) => invoke<void>("stop_service", { id }),
  restart: (id: string) => invoke<void>("restart_service", { id }),
  forceStop: (id: string, confirmed: boolean) => invoke<void>("force_stop_service", { id, confirmed }),
  reload: (id: string) => invoke<CommandOutput>("reload_service", { id }),
  testConfig: (id: string) => invoke<CommandOutput>("test_service_config", { id }),
  startAll: () => invoke<void>("start_all"),
  stopAll: () => invoke<void>("stop_all"),
  restartAll: () => invoke<void>("restart_all"),
  listPorts: () => invoke<PortEntry[]>("list_ports"),
  checkPort: (port: number) => invoke<PortEntry[]>("check_port", { port }),
  getLogs: (filter: LogFilter) => invoke<LogLine[]>("get_logs", { filter }),
  clearLogs: (serviceId: string | null) => invoke<void>("clear_logs", { serviceId }),
  exportLogs: (path: string, filter: LogFilter) => invoke<number>("export_logs", { path, filter }),
  rotateLogs: (serviceId: string | null) => invoke<number>("rotate_logs", { serviceId }),
  getEvents: () => invoke<AppEvent[]>("get_events"),
  clearEvents: () => invoke<void>("clear_events"),
  openServiceUrl: (id: string, https: boolean) => invoke<void>("open_service_url", { id, https }),
  openServiceFolder: (id: string, key: string) => invoke<void>("open_service_folder", { id, key }),
  openConfigFile: (id: string) => invoke<void>("open_config_file", { id }),
  openDataDir: () => invoke<void>("open_data_dir"),
  setSecret: (id: string, password: string) => invoke<void>("set_secret", { id, password }),
  hasSecret: (id: string) => invoke<boolean>("has_secret", { id }),
  testDbConnection: (id: string) => invoke<DbTestResult>("test_db_connection", { id }),
  agentStatus: (id: string) => invoke<AgentStatus | null>("agent_status", { id }),
  list4dWindowsServices: () => invoke<Suggestion[]>("list_4d_windows_services"),
  detectPaths: (kind: ServiceKind) => invoke<Suggestion[]>("detect_paths", { kind }),
  resolveAppVersion: (path: string) => invoke<string | null>("resolve_app_version", { path }),
  appInfo: () => invoke<AppInfo>("app_info"),
  checkUpdate: () => invoke<UpdateInfo | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
};

export const events = {
  onOverview: (cb: (o: Overview) => void): Promise<UnlistenFn> => listen<Overview>("overview", (e) => cb(e.payload)),
  onLogs: (cb: (l: LogLine[]) => void): Promise<UnlistenFn> => listen<LogLine[]>("logs", (e) => cb(e.payload)),
  onEvent: (cb: (e: AppEvent) => void): Promise<UnlistenFn> => listen<AppEvent>("event", (e) => cb(e.payload)),
  onUpdateProgress: (cb: (p: UpdateProgress) => void): Promise<UnlistenFn> =>
    listen<UpdateProgress>("update-progress", (e) => cb(e.payload)),
};

/** Message d'erreur lisible (les erreurs Rust sont sérialisées en texte). */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}
