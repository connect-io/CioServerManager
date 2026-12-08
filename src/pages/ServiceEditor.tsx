import { Database, Globe, Hexagon, Plus, Save, Server, Trash2, Wand2, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "../api/client";
import type {
  AgentStatus,
  FourDEdition,
  FourDLaunchMode,
  FourDServiceOptions,
  FourDSettings,
  HealthKind,
  NginxSettings,
  NodeSettings,
  PostgresSettings,
  ServiceConfig,
  ServiceKind,
  Suggestion,
  SystemManager,
  Validation,
} from "../api/types";
import { AsyncButton, Card, ConfirmDialog, Field, Messages, NumberInput, PageHeader, PathInput, PortInput, SectionTitle, Select, TextInput, Toggle } from "../components/ui";
import { KIND_LABEL } from "../lib/format";
import { useServices, useStore } from "../lib/store";

const isMac = navigator.userAgent.includes("Mac");

function Grid({ children }: { children: ReactNode }) {
  return <div className="grid grid-cols-1 gap-4 md:grid-cols-2">{children}</div>;
}

function Suggestions({ kind, onPick }: { kind: ServiceKind; onPick: (p: string) => void }) {
  const [list, setList] = useState<Suggestion[]>([]);
  useEffect(() => {
    api.detectPaths(kind).then(setList).catch(() => setList([]));
  }, [kind]);
  if (!list.length) return null;
  return (
    <div className="mt-1.5 flex flex-wrap items-center gap-1">
      <Wand2 className="h-3.5 w-3.5 text-slate-400" />
      {list.map((s) => (
        <button key={s.path} type="button" className="rounded border border-slate-200 px-1.5 py-0.5 font-mono text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800" title={s.path} onClick={() => onPick(s.path)}>
          {s.label} · {s.path.length > 48 ? "…" + s.path.slice(-46) : s.path}
        </button>
      ))}
    </div>
  );
}

/** Mot de passe stocké dans le trousseau macOS / Gestionnaire d'identifiants Windows (jamais en clair). */
export function PasswordField({ serviceId }: { serviceId: string }) {
  const { run } = useStore();
  const [has, setHas] = useState<boolean | null>(null);
  const [pw, setPw] = useState("");
  useEffect(() => {
    api.hasSecret(serviceId).then(setHas).catch(() => setHas(false));
  }, [serviceId]);
  return (
    <div className="flex flex-wrap items-center gap-2">
      <input className="input max-w-xs" type="password" autoComplete="new-password" placeholder={has ? "•••••••• (enregistré)" : "Mot de passe"} value={pw} onChange={(e) => setPw(e.target.value)} />
      <AsyncButton
        disabled={!pw}
        onClick={async () => {
          const ok = await run(() => api.setSecret(serviceId, pw), "Mot de passe enregistré dans le trousseau");
          if (ok !== undefined) {
            setPw("");
            setHas(true);
          }
        }}
      >
        Enregistrer
      </AsyncButton>
      {has && (
        <AsyncButton
          variant="ghost"
          onClick={async () => {
            await run(() => api.setSecret(serviceId, ""), "Mot de passe supprimé");
            setHas(false);
          }}
        >
          Supprimer
        </AsyncButton>
      )}
    </div>
  );
}

const EDITION_LABEL: Record<FourDEdition, string> = { server: "4D Server", standalone: "4D monoposte" };

/** Édition déduite du nom de l'application choisie (4D Server.app / 4D.app, 4D Server.exe / 4D.exe). */
export function guessEdition(path: string): FourDEdition | undefined {
  const name = (path.split(/[\\/]/).filter(Boolean).pop() ?? "").toLowerCase().replace(/\.(app|exe)$/, "");
  if (name === "4d server" || name === "4dserver") return "server";
  if (name === "4d") return "standalone";
  return undefined;
}

/** macOS : 4D et 4D Server sont installés côte à côte (/Applications/4D 21.2/4D.app et 4D Server.app). */
function siblingApp(path: string, edition: FourDEdition): string {
  if (!/\.app$/i.test(path)) return path;
  return path.replace(/[^/]+\.app$/i, edition === "server" ? "4D Server.app" : "4D.app");
}

const DEFAULT_SERVICE_OPTIONS: FourDServiceOptions = { runAtLogin: true, restartOnCrash: false, windowsServiceName: "" };

function Segmented<T extends string>({ value, options, onChange }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <div className="inline-flex rounded-lg border border-slate-200 p-0.5 dark:border-slate-700">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          className={`rounded-md px-3 py-1.5 text-sm ${o.value === value ? "bg-blue-600 text-white" : "hover:bg-slate-100 dark:hover:bg-slate-800"}`}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Mode de lancement de 4D : application (lancée par CIO Server Manager) ou service système. */
function FourDLaunchSection({ s, set, serviceId, isNew }: { s: FourDSettings; set: (p: Partial<FourDSettings>) => void; serviceId: string; isNew: boolean }) {
  const mode: FourDLaunchMode = s.launchMode ?? "application";
  const opts = { ...DEFAULT_SERVICE_OPTIONS, ...s.service };
  const setOpts = (p: Partial<FourDServiceOptions>) => set({ service: { ...opts, ...p } });
  const [agent, setAgent] = useState<AgentStatus | null>(null);
  const [winServices, setWinServices] = useState<Suggestion[] | null>(null);

  useEffect(() => {
    if (mode !== "service" || isNew) return;
    if (isMac) api.agentStatus(serviceId).then(setAgent).catch(() => setAgent(null));
  }, [mode, serviceId, isNew, s]);
  const loadWinServices = () => api.list4dWindowsServices().then(setWinServices).catch(() => setWinServices([]));
  useEffect(() => {
    if (mode === "service" && !isMac && winServices === null) loadWinServices();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode]);

  return (
    <div className="space-y-3 rounded-lg border border-slate-200 p-4 dark:border-slate-700">
      <Field label="Mode de lancement">
        <Segmented<FourDLaunchMode>
          value={mode}
          onChange={(v) => set({ launchMode: v, service: opts })}
          options={[
            { value: "application", label: "Application" },
            { value: "service", label: "Service" },
          ]}
        />
      </Field>
      {mode === "application" ? (
        <p className="muted text-sm">4D est lancé par CIO Server Manager comme une application ordinaire, dans votre session, uniquement quand vous le démarrez.</p>
      ) : isMac ? (
        <>
          <p className="muted text-sm">
            4D est confié à <strong>launchd</strong> : CIO Server Manager crée un agent dans <span className="font-mono">~/Library/LaunchAgents</span> à l'enregistrement, avec la même ligne de commande. Aucun droit administrateur n'est nécessaire. L'arrêt reste l'arrêt propre de 4D.
          </p>
          <Toggle checked={opts.runAtLogin} onChange={(v) => setOpts({ runAtLogin: v })} label="Démarrer 4D à l'ouverture de session" description="Même si CIO Server Manager n'est pas ouvert. Un démarrage avant toute ouverture de session nécessiterait un démon système, donc des droits administrateur." />
          <Toggle checked={opts.restartOnCrash} onChange={(v) => setOpts({ restartOnCrash: v })} label="Relancer 4D après un plantage" description="Une fermeture normale (Quitter, QUIT 4D) n'est jamais relancée." />
          {isNew ? (
            <p className="muted text-xs">L'agent sera créé à l'enregistrement du service.</p>
          ) : agent ? (
            <p className="text-xs">
              Agent <span className="font-mono">{agent.label}</span> :{" "}
              {agent.installed ? (agent.pid ? `installé, 4D en cours (PID ${agent.pid})` : agent.loaded ? "installé et chargé" : "installé") : "pas encore installé (il le sera à l'enregistrement)"}
            </p>
          ) : null}
        </>
      ) : s.edition === "standalone" ? (
        <p className="rounded-lg bg-amber-50 p-3 text-sm text-amber-800 dark:bg-amber-950/50 dark:text-amber-300">
          Sous Windows, seul 4D Server peut être enregistré comme service (documentation 4D). Choisissez l'édition 4D Server ou le mode application.
        </p>
      ) : (
        <>
          <ol className="muted list-decimal space-y-1 pl-5 text-sm">
            <li>Ouvrez cette base avec 4D Server lancé en administrateur (clic droit → Exécuter en tant qu'administrateur).</li>
            <li>Menu <strong>Fichier → Enregistrer l'application comme un Service</strong>, puis quittez 4D Server.</li>
            <li>Choisissez le service ci-dessous. Il démarrera avec la machine, avant toute ouverture de session, en mode headless.</li>
          </ol>
          <Field label="Service Windows de 4D Server">
            <div className="flex gap-2">
              <TextInput value={opts.windowsServiceName} onChange={(v) => setOpts({ windowsServiceName: v })} mono placeholder="Nom du service" />
              <AsyncButton onClick={loadWinServices}>Actualiser</AsyncButton>
            </div>
            {winServices && winServices.length > 0 && (
              <div className="mt-1.5 flex flex-wrap gap-1">
                {winServices.map((w) => (
                  <button key={w.path} type="button" className="rounded border border-slate-200 px-1.5 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800" onClick={() => setOpts({ windowsServiceName: w.path })}>
                    {w.label} · <span className="font-mono">{w.path}</span>
                  </button>
                ))}
              </div>
            )}
            {winServices && winServices.length === 0 && <p className="muted mt-1 text-xs">Aucun service 4D détecté.</p>}
          </Field>
          <p className="muted text-xs">Le compte « Système local » est utilisé par défaut : pour imprimer ou accéder à des volumes réseau, changez-le dans Services → 4D Server → Propriétés → Connexion.</p>
        </>
      )}
    </div>
  );
}

function FourDForm({ s, set, serviceId, isNew }: { s: FourDSettings; set: (p: Partial<FourDSettings>) => void; serviceId: string; isNew: boolean }) {
  const { run } = useStore();
  const edition: FourDEdition = s.edition ?? "server";
  const label = EDITION_LABEL[edition];
  const setPath = (p: string) => set({ executablePath: p, ...(guessEdition(p) ? { edition: guessEdition(p) } : {}) });
  return (
    <>
      <SectionTitle>{label}</SectionTitle>
      <div className="space-y-4">
        <Field label="Édition" hint="4D Server : base partagée par des postes clients 4D (serveur d'application). 4D monoposte : base ouverte localement par 4D, avec son serveur Web et SQL.">
          <Segmented<FourDEdition>
            value={edition}
            onChange={(e) => set({ edition: e, executablePath: siblingApp(s.executablePath, e) })}
            options={[
              { value: "server", label: EDITION_LABEL.server },
              { value: "standalone", label: EDITION_LABEL.standalone },
            ]}
          />
        </Field>
        <FourDLaunchSection s={s} set={set} serviceId={serviceId} isNew={isNew} />
        <Field label={isMac ? `Application ${label} (.app)` : `Exécutable ${edition === "server" ? "4D Server.exe" : "4D.exe"}`}>
          <PathInput value={s.executablePath} onChange={setPath} allowApp={isMac} filters={isMac ? undefined : [{ name: label, extensions: ["exe"] }]} />
          <Suggestions kind="fourd" onPick={setPath} />
        </Field>
        <Field label="Structure ou projet 4D" hint=".4DProject, .4DB, .4DC, .4DLink (ou paquet .4dbase sous macOS)">
          <PathInput value={s.structurePath} onChange={(v) => set({ structurePath: v })} filters={[{ name: "Structure 4D", extensions: ["4DProject", "4dproject", "4DB", "4db", "4DC", "4dc", "4DLink", "4dlink", "4dbase"] }]} />
        </Field>
        <Field label="Fichier de données (.4DD)" hint="Vide : 4D ouvre le dernier fichier de données utilisé.">
          <PathInput value={s.dataPath} onChange={(v) => set({ dataPath: v })} filters={[{ name: "Données 4D", extensions: ["4DD", "4dd"] }]} />
        </Field>
        <Grid>
          <Field label="Version de 4D" hint="Ex. « 19 R4 », « 20 R7 », « 21 ». Détermine les options autorisées.">
            <div className="flex gap-2">
              <TextInput value={s.version} onChange={(v) => set({ version: v })} placeholder="Détection automatique" />
              <AsyncButton
                title="Lire la version de l'application"
                disabled={!s.executablePath}
                onClick={async () => {
                  const v = await run(() => api.resolveAppVersion(s.executablePath));
                  if (v) set({ version: v });
                }}
              >
                Détecter
              </AsyncButton>
            </div>
          </Field>
          <Field label="Mode d'ouverture (--opening-mode)">
            <Select
              value={s.openingMode}
              onChange={(v) => set({ openingMode: v })}
              options={[
                { value: "", label: "Par défaut" },
                { value: "interpreted", label: "Interprété" },
                { value: "compiled", label: "Compilé" },
              ]}
            />
          </Field>
        </Grid>
        <div className="rounded-lg bg-slate-50 p-3 text-xs text-slate-600 dark:bg-slate-800/60 dark:text-slate-400">
          Les ports ci-dessous sont ceux définis dans les Propriétés de la structure 4D. Ils servent à la surveillance et à la détection de conflits : la ligne de commande 4D ne permet pas de les modifier.
        </div>
        <Grid>
          {edition === "server" && (
            <Field label="Port du serveur d'application">
              <PortInput value={s.appServerPort} onChange={(v) => set({ appServerPort: v })} placeholder="19813" />
            </Field>
          )}
          <Field label="Port du serveur SQL">
            <PortInput value={s.sqlPort} onChange={(v) => set({ sqlPort: v })} placeholder="19812" />
          </Field>
          <Field label="Port Web HTTP">
            <PortInput value={s.httpPort} onChange={(v) => set({ httpPort: v })} placeholder="80" />
          </Field>
          <Field label="Port Web HTTPS">
            <PortInput value={s.httpsPort} onChange={(v) => set({ httpsPort: v })} placeholder="443" />
          </Field>
          <Field label="Adresse pour les vérifications" hint="Par défaut 127.0.0.1">
            <TextInput value={s.host} onChange={(v) => set({ host: v })} placeholder="127.0.0.1" mono />
          </Field>
          <Field label="--user-param" hint="Chaîne transmise à 4D (ne doit pas commencer par « - »).">
            <TextInput value={s.userParam} onChange={(v) => set({ userParam: v })} />
          </Field>
        </Grid>
        <Toggle checked={s.headless} onChange={(v) => set({ headless: v })} label="Mode headless (--headless)" description="Sans interface. Ne peut être fermé que par QUIT 4D ou le gestionnaire de tâches : configurez une URL d'arrêt." />
        <Toggle checked={s.skipOnStartup} onChange={(v) => set({ skipOnStartup: v })} label="Ignorer On Startup (--skip-onstartup)" description="Disponible à partir de 4D v20." />
        <Field label="Arguments supplémentaires" hint="Uniquement des options documentées par 4D (ex. --webadmin-settings-file, --startup-method en v20+). Les guillemets sont pris en charge.">
          <TextInput value={s.extraArgs} onChange={(v) => set({ extraArgs: v })} mono placeholder='--webadmin-settings-file "/chemin/settings.4DSettings"' />
        </Field>
        <Field label="URL d'arrêt propre (facultatif)" hint="URL HTTP d'une méthode de votre application qui exécute QUIT 4D. Sinon, une demande « Quitter » est envoyée au système.">
          <TextInput value={s.shutdownUrl} onChange={(v) => set({ shutdownUrl: v })} mono placeholder="http://127.0.0.1/admin/quit?token=…" />
        </Field>
      </div>
    </>
  );
}

function NginxForm({ s, set }: { s: NginxSettings; set: (p: Partial<NginxSettings>) => void }) {
  return (
    <>
      <SectionTitle>Nginx</SectionTitle>
      <div className="space-y-4">
        <Field label="Exécutable Nginx" hint="Vide : recherché dans le PATH (Homebrew : /opt/homebrew/bin/nginx).">
          <PathInput value={s.executablePath} onChange={(v) => set({ executablePath: v })} />
          <Suggestions kind="nginx" onPick={(p) => set({ executablePath: p })} />
        </Field>
        <Grid>
          <Field label="Dossier d'installation (préfixe -p)" hint="Vide pour Homebrew (préfixe compilé).">
            <PathInput value={s.installDir} onChange={(v) => set({ installDir: v })} directory />
          </Field>
          <Field label="Fichier nginx.conf (-c)" hint="Vide : fichier par défaut de l'installation.">
            <PathInput value={s.confPath} onChange={(v) => set({ confPath: v })} filters={[{ name: "Configuration", extensions: ["conf"] }]} />
          </Field>
          <Field label="Dossier des logs">
            <PathInput value={s.logsDir} onChange={(v) => set({ logsDir: v })} directory />
          </Field>
          <Field label="Fichier PID (facultatif)" hint="Déduit de la directive « pid » si vide.">
            <PathInput value={s.pidPath} onChange={(v) => set({ pidPath: v })} />
          </Field>
          <Field label="Port HTTP">
            <PortInput value={s.httpPort} onChange={(v) => set({ httpPort: v })} placeholder="80" />
          </Field>
          <Field label="Port HTTPS">
            <PortInput value={s.httpsPort} onChange={(v) => set({ httpsPort: v })} placeholder="443" />
          </Field>
          <Field label="Adresse pour les vérifications">
            <TextInput value={s.host} onChange={(v) => set({ host: v })} placeholder="127.0.0.1" mono />
          </Field>
          <Field label="Arguments supplémentaires" hint="Ex. -g &quot;worker_processes 2;&quot;">
            <TextInput value={s.extraArgs} onChange={(v) => set({ extraArgs: v })} mono />
          </Field>
        </Grid>
      </div>
    </>
  );
}

function NodeForm({ s, set }: { s: NodeSettings; set: (p: Partial<NodeSettings>) => void }) {
  return (
    <>
      <SectionTitle>Application Node.js</SectionTitle>
      <div className="space-y-4">
        <Field label="Exécutable Node.js" hint="Vide : node du PATH. npm/pnpm/yarn sont recherchés à côté de cet exécutable.">
          <PathInput value={s.nodePath} onChange={(v) => set({ nodePath: v })} />
          <Suggestions kind="node" onPick={(p) => set({ nodePath: p })} />
        </Field>
        <Field label="Dossier du projet">
          <PathInput value={s.projectDir} onChange={(v) => set({ projectDir: v })} directory />
        </Field>
        <Grid>
          <Field label="Commande de démarrage" hint="node, npm, npx, pnpm, yarn ou bun — sans opérateur de shell.">
            <TextInput value={s.command} onChange={(v) => set({ command: v })} mono placeholder="npm run start" />
            <div className="mt-1.5 flex flex-wrap gap-1">
              {["node server.js", "npm run start", "npm run dev", "npm run start:prod", "pnpm start", "yarn start"].map((c) => (
                <button key={c} type="button" className="rounded border border-slate-200 px-1.5 py-0.5 font-mono text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800" onClick={() => set({ command: c })}>
                  {c}
                </button>
              ))}
            </div>
          </Field>
          <Field label="Répertoire de travail" hint="Vide : dossier du projet.">
            <PathInput value={s.workingDir} onChange={(v) => set({ workingDir: v })} directory />
          </Field>
          <Field label="Port de l'application" hint="Transmis via la variable PORT.">
            <PortInput value={s.port} onChange={(v) => set({ port: v })} placeholder="3000" />
          </Field>
          <Field label="Mode">
            <Select
              value={s.mode}
              onChange={(v) => set({ mode: v })}
              options={[
                { value: "production", label: "Production (NODE_ENV=production)" },
                { value: "development", label: "Développement (NODE_ENV=development)" },
              ]}
            />
          </Field>
          <Field label="Hôte (HOST / HOSTNAME)" hint="Facultatif">
            <TextInput value={s.host} onChange={(v) => set({ host: v })} mono placeholder="127.0.0.1" />
          </Field>
          <Field label="Fichier .env" hint="Relatif au répertoire de travail ou absolu.">
            <PathInput value={s.envFile} onChange={(v) => set({ envFile: v })} />
          </Field>
        </Grid>
        <Field label="Variables d'environnement">
          <div className="space-y-1.5">
            {s.env.map((e, i) => (
              <div key={i} className="flex gap-2">
                <input className="input w-1/3 font-mono text-[13px]" value={e.key} placeholder="NOM" onChange={(ev) => set({ env: s.env.map((x, j) => (j === i ? { ...x, key: ev.target.value } : x)) })} />
                <input
                  className="input flex-1 font-mono text-[13px]"
                  value={e.value}
                  type={/pass|secret|token|key/i.test(e.key) ? "password" : "text"}
                  placeholder="valeur"
                  onChange={(ev) => set({ env: s.env.map((x, j) => (j === i ? { ...x, value: ev.target.value } : x)) })}
                />
                <button className="btn btn-ghost" onClick={() => set({ env: s.env.filter((_, j) => j !== i) })} aria-label="Supprimer">
                  <X className="h-4 w-4" />
                </button>
              </div>
            ))}
            <button className="btn btn-default btn-sm" onClick={() => set({ env: [...s.env, { key: "", value: "" }] })}>
              <Plus className="h-3.5 w-3.5" /> Ajouter une variable
            </button>
            <p className="muted text-xs">Les variables dont le nom évoque un secret (PASSWORD, TOKEN, KEY…) sont exclues des exports.</p>
          </div>
        </Field>
        <Grid>
          <Toggle checked={s.restartOnCrash} onChange={(v) => set({ restartOnCrash: v })} label="Redémarrage automatique en cas de plantage" />
          <Field label="Nombre maximal de redémarrages">
            <NumberInput value={s.maxRestarts} onChange={(v) => set({ maxRestarts: v ?? 0 })} />
          </Field>
        </Grid>
      </div>
    </>
  );
}

function PostgresForm({ s, set, serviceId, isNew }: { s: PostgresSettings; set: (p: Partial<PostgresSettings>) => void; serviceId: string; isNew: boolean }) {
  return (
    <>
      <SectionTitle>PostgreSQL</SectionTitle>
      <div className="space-y-4">
        <Grid>
          <Field label="Dossier d'installation" hint="Contient bin/pg_ctl.">
            <PathInput value={s.installDir} onChange={(v) => set({ installDir: v })} directory />
          </Field>
          <Field label="pg_ctl" hint="Vide : <installation>/bin/pg_ctl ou PATH.">
            <PathInput value={s.pgCtlPath} onChange={(v) => set({ pgCtlPath: v })} />
            <Suggestions kind="postgres" onPick={(p) => set({ pgCtlPath: p })} />
          </Field>
          <Field label="Dossier des données (PGDATA)">
            <PathInput value={s.dataDir} onChange={(v) => set({ dataDir: v })} directory />
          </Field>
          <Field label="postgresql.conf" hint="Vide : celui du dossier des données.">
            <PathInput value={s.confPath} onChange={(v) => set({ confPath: v })} filters={[{ name: "Configuration", extensions: ["conf"] }]} />
          </Field>
          <Field label="Port">
            <PortInput value={s.port} onChange={(v) => set({ port: v })} placeholder="5432" />
          </Field>
          <Field label="Hôte">
            <TextInput value={s.host} onChange={(v) => set({ host: v })} mono placeholder="127.0.0.1" />
          </Field>
          <Field label="Base de données">
            <TextInput value={s.database} onChange={(v) => set({ database: v })} mono placeholder="postgres" />
          </Field>
          <Field label="Utilisateur (facultatif)">
            <TextInput value={s.user} onChange={(v) => set({ user: v })} mono />
          </Field>
          <Field label="Fichier de log (pg_ctl -l)" hint="Vide : géré par l'application.">
            <PathInput value={s.logFile} onChange={(v) => set({ logFile: v })} />
          </Field>
        </Grid>
        <Field label="Mot de passe" hint="Stocké uniquement dans le trousseau macOS ou le Gestionnaire d'identifiants Windows.">
          {isNew ? <p className="muted text-sm">Enregistrez d'abord le service pour définir le mot de passe.</p> : <PasswordField serviceId={serviceId} />}
        </Field>
      </div>
    </>
  );
}

const KINDS: { key: ServiceKind | "fourd-standalone"; kind: ServiceKind; label: string; icon: ReactNode; text: string }[] = [
  { key: "fourd", kind: "fourd", label: "4D Server", icon: <Hexagon className="h-6 w-6" />, text: "Base 4D partagée avec des postes clients (structure + données)" },
  { key: "fourd-standalone", kind: "fourd", label: "4D monoposte", icon: <Hexagon className="h-6 w-6" />, text: "Base 4D ouverte localement avec 4D (structure + données)" },
  { key: "nginx", kind: "nginx", label: KIND_LABEL.nginx, icon: <Globe className="h-6 w-6" />, text: "Serveur Web / proxy inverse" },
  { key: "node", kind: "node", label: KIND_LABEL.node, icon: <Server className="h-6 w-6" />, text: "Application Node.js, Next.js…" },
  { key: "postgres", kind: "postgres", label: KIND_LABEL.postgres, icon: <Database className="h-6 w-6" />, text: "Serveur de base de données (module facultatif)" },
];

export function ServiceEditor({ id }: { id: string | null }) {
  const { config, saveConfig, navigate, run } = useStore();
  const services = useServices();
  const existing = id ? services.find((s) => s.id === id) : undefined;
  const [draft, setDraft] = useState<ServiceConfig | null>(existing ? structuredClone(existing) : null);
  const [validation, setValidation] = useState<Validation | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const timer = useRef<number>();

  useEffect(() => {
    setDraft(existing ? structuredClone(existing) : null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  // Validation en direct (côté Rust), avec anti-rebond.
  useEffect(() => {
    if (!draft) return;
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      api.validateService(draft).then(setValidation).catch(() => {});
    }, 400);
    return () => window.clearTimeout(timer.current);
  }, [draft]);

  const others = useMemo(() => services.filter((s) => s.id !== draft?.id), [services, draft?.id]);

  if (!config) return null;

  if (!draft) {
    return (
      <div>
        <PageHeader title="Ajouter un service" subtitle="Choisissez le type de service à administrer. Plusieurs instances d'un même type sont possibles." />
        <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
          {KINDS.filter((k) => k.kind !== "postgres" || config.general.postgresModuleEnabled).map((k) => (
            <button
              key={k.key}
              className="card flex items-center gap-4 p-5 text-left transition hover:border-blue-400 hover:shadow-md"
              onClick={async () => {
                const s = await run(() => api.newService(k.key));
                if (s) setDraft(s);
              }}
            >
              <div className="flex h-12 w-12 items-center justify-center rounded-xl bg-blue-50 text-blue-700 dark:bg-blue-950 dark:text-blue-300">{k.icon}</div>
              <div>
                <div className="font-semibold">{k.label}</div>
                <div className="muted text-sm">{k.text}</div>
              </div>
            </button>
          ))}
        </div>
        {!config.general.postgresModuleEnabled && <p className="muted mt-4 text-sm">Le module PostgreSQL peut être activé dans les Paramètres.</p>}
      </div>
    );
  }

  const isNew = !existing;
  const setBase = (p: Partial<ServiceConfig>) => setDraft((d) => (d ? ({ ...d, ...p } as ServiceConfig) : d));
  const setSettings = (p: object) => setDraft((d) => (d ? ({ ...d, settings: { ...d.settings, ...p } } as ServiceConfig) : d));

  const save = async () => {
    const profile = config.profiles[config.activeProfile];
    const list = isNew ? [...profile.services, draft] : profile.services.map((s) => (s.id === draft.id ? draft : s));
    const saved = await saveConfig({ ...config, profiles: { ...config.profiles, [config.activeProfile]: { services: list } } });
    if (saved) navigate({ page: "service", id: draft.id });
  };

  const remove = async () => {
    const profile = config.profiles[config.activeProfile];
    const list = profile.services.filter((s) => s.id !== draft.id).map((s) => ({ ...s, dependsOn: s.dependsOn.filter((d) => d !== draft.id) }));
    const saved = await saveConfig({ ...config, profiles: { ...config.profiles, [config.activeProfile]: { services: list } } });
    if (saved) navigate({ page: "dashboard" });
  };

  const systemManagers: { value: SystemManager | ""; label: string }[] = [
    { value: "", label: "Aucun (processus piloté directement)" },
    ...(isMac
      ? [
          { value: "homebrew" as const, label: "Homebrew Services (brew services)" },
          { value: "launchd" as const, label: "launchd (agent utilisateur)" },
        ]
      : [{ value: "windowsService" as const, label: "Service Windows (sc.exe)" }]),
  ];

  return (
    <div className="pb-20">
      <PageHeader
        title={isNew ? `Nouveau service ${draft.kind === "fourd" ? EDITION_LABEL[draft.settings.edition ?? "server"] : KIND_LABEL[draft.kind]}` : `Configuration — ${existing?.name}`}
        subtitle="Les modifications sont enregistrées dans le fichier de configuration local (une sauvegarde est conservée)."
        actions={
          <>
            {!isNew && (
              <button className="btn btn-default text-red-600" onClick={() => setConfirmDelete(true)}>
                <Trash2 className="h-4 w-4" /> Supprimer
              </button>
            )}
            <button className="btn btn-default" onClick={() => navigate(isNew ? { page: "dashboard" } : { page: "service", id: draft.id })}>
              Annuler
            </button>
            <AsyncButton variant="primary" icon={<Save className="h-4 w-4" />} disabled={!draft.name.trim()} onClick={save}>
              Enregistrer
            </AsyncButton>
          </>
        }
      />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[1fr_340px]">
        <div className="space-y-4">
          <Card className="p-5">
            <SectionTitle>Général</SectionTitle>
            <div className="space-y-4">
              <Grid>
                <Field label="Nom de l'instance">
                  <TextInput value={draft.name} onChange={(v) => setBase({ name: v })} />
                </Field>
                <Field label="Ordre de démarrage" hint="Les plus petits démarrent en premier (après leurs dépendances).">
                  <NumberInput value={draft.startOrder} onChange={(v) => setBase({ startOrder: v ?? 0 })} />
                </Field>
              </Grid>
              <Toggle checked={draft.enabled} onChange={(v) => setBase({ enabled: v })} label="Service activé" description="Un service désactivé n'est ni démarré ni inclus dans les actions groupées." />
              <Toggle checked={draft.autoStart} onChange={(v) => setBase({ autoStart: v })} label="Démarrage automatique" description="Démarré au lancement de l'application (si l'option générale est active)." />
              {others.length > 0 && (
                <Field label="Dépend de" hint="Ces services sont démarrés et doivent être opérationnels avant celui-ci.">
                  <div className="flex flex-wrap gap-2">
                    {others.map((o) => {
                      const on = draft.dependsOn.includes(o.id);
                      return (
                        <button
                          key={o.id}
                          type="button"
                          onClick={() => setBase({ dependsOn: on ? draft.dependsOn.filter((d) => d !== o.id) : [...draft.dependsOn, o.id] })}
                          className={`rounded-full border px-2.5 py-1 text-xs ${on ? "border-blue-600 bg-blue-600 text-white" : "border-slate-300 hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"}`}
                        >
                          {o.name}
                        </button>
                      );
                    })}
                  </div>
                </Field>
              )}
            </div>
          </Card>

          <Card className="p-5">
            {draft.kind === "fourd" && <FourDForm s={draft.settings} set={setSettings} serviceId={draft.id} isNew={isNew} />}
            {draft.kind === "nginx" && <NginxForm s={draft.settings} set={setSettings} />}
            {draft.kind === "node" && <NodeForm s={draft.settings} set={setSettings} />}
            {draft.kind === "postgres" && <PostgresForm s={draft.settings} set={setSettings} serviceId={draft.id} isNew={isNew} />}
          </Card>

          <Card className="p-5">
            <SectionTitle>Vérification de disponibilité</SectionTitle>
            <p className="muted mb-3 text-sm">Distingue un service simplement lancé d'un service réellement opérationnel.</p>
            <Grid>
              <Field label="Type">
                <Select<HealthKind>
                  value={draft.health.kind}
                  onChange={(v) => setBase({ health: { ...draft.health, kind: v } })}
                  options={[
                    { value: "auto", label: "Automatique (selon le service)" },
                    { value: "http", label: "Requête HTTP(S)" },
                    { value: "tcp", label: "Connexion TCP" },
                    { value: "none", label: "Aucune" },
                  ]}
                />
              </Field>
              <Field label="Cible" hint="URL (HTTP) ou hôte:port (TCP). Vide : déduite des ports.">
                <TextInput value={draft.health.target} onChange={(v) => setBase({ health: { ...draft.health, target: v } })} mono disabled={draft.health.kind === "auto" || draft.health.kind === "none"} />
              </Field>
              <Field label="Intervalle (s)">
                <NumberInput value={draft.health.intervalSecs} onChange={(v) => setBase({ health: { ...draft.health, intervalSecs: v ?? 10 } })} min={2} />
              </Field>
              <Field label="Délai d'attente (ms)">
                <NumberInput value={draft.health.timeoutMs} onChange={(v) => setBase({ health: { ...draft.health, timeoutMs: v ?? 2000 } })} min={200} />
              </Field>
              <Field label="Délai de démarrage (s)">
                <NumberInput value={draft.startTimeoutSecs} onChange={(v) => setBase({ startTimeoutSecs: v ?? 60 })} min={5} />
              </Field>
              <Field label="Délai d'arrêt propre (s)" hint="Au-delà, un arrêt forcé peut être proposé (avec confirmation).">
                <NumberInput value={draft.stopTimeoutSecs} onChange={(v) => setBase({ stopTimeoutSecs: v ?? 30 })} min={3} />
              </Field>
            </Grid>
          </Card>

          {draft.kind !== "fourd" && <Card className="p-5">
            <SectionTitle>Gestion par le système (facultatif)</SectionTitle>
            <p className="muted mb-3 text-sm">Pour un service installé comme service système, le démarrage et l'arrêt passent par le gestionnaire du système. Une élévation de privilèges est demandée uniquement si nécessaire.</p>
            <Grid>
              <Field label="Gestionnaire">
                <Select<SystemManager | "">
                  value={draft.systemService?.manager ?? ""}
                  onChange={(v) => setBase({ systemService: v ? { manager: v, name: draft.systemService?.name ?? "" } : null })}
                  options={systemManagers}
                />
              </Field>
              <Field label="Nom du service" hint="Formule Homebrew, label launchd ou nom du service Windows.">
                <TextInput value={draft.systemService?.name ?? ""} onChange={(v) => draft.systemService && setBase({ systemService: { ...draft.systemService, name: v } })} mono disabled={!draft.systemService} />
              </Field>
            </Grid>
          </Card>}
        </div>

        <div className="xl:sticky xl:top-0 xl:self-start">
          <Card className="p-4">
            <SectionTitle>Validation</SectionTitle>
            {!validation ? (
              <p className="muted text-sm">Vérification…</p>
            ) : validation.errors.length + validation.warnings.length + validation.info.length === 0 ? (
              <p className="text-sm text-green-700 dark:text-green-400">Aucun problème détecté.</p>
            ) : (
              <Messages {...validation} />
            )}
            {validation && validation.errors.length > 0 && <p className="muted mt-3 text-xs">La configuration peut être enregistrée, mais le service ne pourra pas démarrer tant que ces erreurs subsistent.</p>}
          </Card>
        </div>
      </div>
      {confirmDelete && (
        <ConfirmDialog
          danger
          title="Supprimer le service"
          confirmLabel="Supprimer"
          message={<p>« {existing?.name} » sera retiré de la configuration. Le processus éventuellement en cours d'exécution n'est pas arrêté.</p>}
          onCancel={() => setConfirmDelete(false)}
          onConfirm={() => {
            setConfirmDelete(false);
            remove();
          }}
        />
      )}
    </div>
  );
}
