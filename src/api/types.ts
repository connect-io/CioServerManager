// Types partagés avec le backend Rust (sérialisation serde en camelCase).

export type ServiceKind = "fourd" | "nginx" | "node" | "postgres";
export type Status = "stopped" | "starting" | "running" | "stopping" | "error";
export type HealthState = "unknown" | "healthy" | "unhealthy";
export type LogLevel = "debug" | "info" | "warn" | "error";
export type ThemeChoice = "system" | "light" | "dark";

/** « server » : 4D Server (client/serveur) ; « standalone » : 4D monoposte. */
export type FourDEdition = "server" | "standalone";

/** « application » : lancé par CIO Server Manager ; « service » : agent launchd (macOS) ou service Windows. */
export type FourDLaunchMode = "application" | "service";

export interface FourDServiceOptions {
  runAtLogin: boolean;
  restartOnCrash: boolean;
  windowsServiceName: string;
}

export interface AgentStatus {
  label: string;
  path: string;
  installed: boolean;
  loaded: boolean;
  pid: number | null;
}

export interface FourDSettings {
  edition: FourDEdition;
  launchMode: FourDLaunchMode;
  service: FourDServiceOptions;
  executablePath: string;
  structurePath: string;
  dataPath: string;
  version: string;
  appServerPort: number | null;
  sqlPort: number | null;
  httpPort: number | null;
  httpsPort: number | null;
  host: string;
  openingMode: "" | "interpreted" | "compiled";
  headless: boolean;
  skipOnStartup: boolean;
  userParam: string;
  extraArgs: string;
  shutdownUrl: string;
}

export interface NginxSettings {
  executablePath: string;
  installDir: string;
  confPath: string;
  logsDir: string;
  pidPath: string;
  httpPort: number | null;
  httpsPort: number | null;
  host: string;
  extraArgs: string;
}

export interface EnvVar {
  key: string;
  value: string;
}

export interface NodeSettings {
  nodePath: string;
  projectDir: string;
  command: string;
  workingDir: string;
  port: number | null;
  host: string;
  env: EnvVar[];
  envFile: string;
  mode: "production" | "development";
  restartOnCrash: boolean;
  maxRestarts: number;
}

export interface PostgresSettings {
  installDir: string;
  pgCtlPath: string;
  dataDir: string;
  confPath: string;
  port: number | null;
  host: string;
  database: string;
  user: string;
  logFile: string;
}

export type HealthKind = "auto" | "none" | "tcp" | "http";

export interface HealthCheckConfig {
  kind: HealthKind;
  target: string;
  intervalSecs: number;
  timeoutMs: number;
  expectedStatus: number[];
}

export type SystemManager = "homebrew" | "launchd" | "windowsService";

export interface SystemServiceBinding {
  manager: SystemManager;
  name: string;
}

interface ServiceBase {
  id: string;
  name: string;
  enabled: boolean;
  autoStart: boolean;
  startOrder: number;
  dependsOn: string[];
  health: HealthCheckConfig;
  stopTimeoutSecs: number;
  startTimeoutSecs: number;
  systemService: SystemServiceBinding | null;
}

export type ServiceConfig =
  | (ServiceBase & { kind: "fourd"; settings: FourDSettings })
  | (ServiceBase & { kind: "nginx"; settings: NginxSettings })
  | (ServiceBase & { kind: "node"; settings: NodeSettings })
  | (ServiceBase & { kind: "postgres"; settings: PostgresSettings });

export interface GeneralSettings {
  theme: ThemeChoice;
  postgresModuleEnabled: boolean;
  autostartServicesOnLaunch: boolean;
  launchAtLogin: boolean;
  minimizeToTray: boolean;
  stopServicesOnExit: boolean;
  notifications: boolean;
  monitorIntervalMs: number;
  logRotateSizeMb: number;
  logRotateKeep: number;
  editorPath: string;
  checkUpdatesOnLaunch: boolean;
}

export interface Profile {
  services: ServiceConfig[];
}

export interface AppConfig {
  version: number;
  activeProfile: string;
  profiles: Record<string, Profile>;
  general: GeneralSettings;
}

export interface HealthResult {
  health: HealthState;
  detail: string;
  latencyMs: number | null;
  checkedAt: string;
}

export interface PortState {
  label: string;
  port: number;
  open: boolean;
  ownedByService: boolean;
  ownerPid: number | null;
  ownerName: string | null;
}

export interface ListeningSocket {
  protocol: string;
  ip: string;
  port: number;
  pid: number | null;
}

export interface UnverifiedProc {
  pid: number;
  name: string;
  reason: string;
}

export interface ServiceView {
  id: string;
  name: string;
  kind: ServiceKind;
  kindLabel: string;
  enabled: boolean;
  moduleEnabled: boolean;
  autoStart: boolean;
  startOrder: number;
  dependsOn: string[];
  status: Status;
  health: HealthResult;
  healthConfigured: boolean;
  pid: number | null;
  processCount: number;
  owned: boolean;
  external: boolean;
  identity: string | null;
  unverified: UnverifiedProc[];
  configuredPorts: PortState[];
  openPorts: ListeningSocket[];
  listenIps: string[];
  uptimeSecs: number | null;
  cpu: number;
  memory: number;
  lastStartedAt: string | null;
  lastError: string | null;
  canForceStop: boolean;
  canReload: boolean;
  canTest: boolean;
  webUrl: string | null;
  webUrlHttps: string | null;
  systemService: string | null;
}

export interface Totals {
  cpu: number;
  memory: number;
  running: number;
  operational: number;
  errors: number;
  total: number;
  machineMemory: number;
  cpuCount: number;
}

export interface PortConflict {
  port: number;
  kind: "duplicate" | "occupied";
  services: string[];
  ownerPid: number | null;
  ownerName: string | null;
}

export interface Overview {
  services: ServiceView[];
  totals: Totals;
  conflicts: PortConflict[];
  updatedAt: string;
}

export interface PortEntry {
  protocol: string;
  ip: string;
  port: number;
  pid: number | null;
  processName: string | null;
  processPath: string | null;
  serviceId: string | null;
  serviceName: string | null;
  configuredBy: string[];
}

export interface AppEvent {
  seq: number;
  ts: string;
  serviceId: string | null;
  serviceName: string | null;
  level: "info" | "success" | "warn" | "error";
  message: string;
}

export interface LogLine {
  seq: number;
  ts: string;
  serviceId: string;
  source: string;
  level: LogLevel;
  text: string;
}

export interface LogFilter {
  serviceIds?: string[];
  minLevel?: LogLevel | null;
  search?: string;
  limit?: number | null;
  afterSeq?: number | null;
}

export interface Validation {
  errors: string[];
  warnings: string[];
  info: string[];
}

export interface ServiceDetails {
  version: string | null;
  folders: [string, string][];
  configFile: string | null;
  logFiles: [string, string][];
  validation: Validation;
  launchPreview: string | null;
}

export interface CommandOutput {
  success: boolean;
  output: string;
}

export interface BackupInfo {
  fileName: string;
  createdAt: string;
  size: number;
}

export interface Suggestion {
  label: string;
  path: string;
}

export interface DbTestResult {
  ready: CommandOutput | null;
  connection: CommandOutput | null;
}

export interface AppInfo {
  version: string;
  dataDir: string;
  os: string;
  arch: string;
}

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  notes: string | null;
  date: string | null;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}
