import { CheckCircle2, ExternalLink, FileCog, FolderOpen, KeyRound, RefreshCw, ShieldCheck, Stethoscope } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api } from "../api/client";
import type { CommandOutput, ServiceDetails } from "../api/types";
import { LogConsole } from "../components/LogConsole";
import { ServiceActions } from "../components/ServiceActions";
import { HealthBadge, StatusBadge } from "../components/Status";
import { AsyncButton, Card, Messages, Modal, PageHeader, SectionTitle, Tabs } from "../components/ui";
import { formatBytes, formatDateTime, formatDuration, formatPercent } from "../lib/format";
import { useServices, useStore } from "../lib/store";
import { PortChip } from "./Dashboard";
import { PasswordField } from "./ServiceEditor";

const FOLDER_LABEL: Record<string, string> = {
  structure: "Dossier de la structure",
  data: "Dossier des données",
  logs: "Dossier des logs",
  install: "Dossier d'installation",
  conf: "Dossier de configuration",
  project: "Dossier du projet",
};

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[170px_1fr] gap-2 py-1.5 text-sm">
      <div className="muted">{label}</div>
      <div className="min-w-0 break-words">{children}</div>
    </div>
  );
}

export function ServicePage({ id, tab: initialTab }: { id: string; tab?: "overview" | "logs" }) {
  const { overview, run, toast } = useStore();
  const cfg = useServices().find((s) => s.id === id);
  const s = overview?.services.find((x) => x.id === id);
  const [tab, setTab] = useState<"overview" | "logs">(initialTab ?? "overview");
  const [details, setDetails] = useState<ServiceDetails | null>(null);
  const [output, setOutput] = useState<{ title: string; out: CommandOutput } | null>(null);

  useEffect(() => setTab(initialTab ?? "overview"), [id, initialTab]);
  const loadDetails = useCallback(async () => {
    setDetails(null);
    const d = await run(() => api.serviceDetails(id));
    if (d) setDetails(d);
  }, [id, run]);
  useEffect(() => {
    loadDetails();
  }, [loadDetails]);

  if (!s || !cfg) return <div className="muted">Service introuvable dans le profil actif.</div>;
  const deps = s.dependsOn.map((d) => overview?.services.find((x) => x.id === d)?.name ?? d);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader
        title={
          <span className="flex items-center gap-3">
            {s.name} <StatusBadge status={s.status} />
          </span>
        }
        subtitle={
          <span className="flex items-center gap-3">
            {s.kindLabel}
            {details?.version && <span>· version {details.version}</span>}
            <HealthBadge s={s} />
          </span>
        }
        actions={<ServiceActions s={s} />}
      />
      <Tabs
        value={tab}
        onChange={setTab}
        tabs={[
          { value: "overview", label: "Vue d'ensemble" },
          { value: "logs", label: "Logs en temps réel" },
        ]}
      />
      {tab === "logs" ? (
        <div className="min-h-0 flex-1">
          <LogConsole serviceId={id} />
        </div>
      ) : (
        <div className="grid min-h-0 grid-cols-1 gap-4 overflow-auto pb-4 xl:grid-cols-2">
          <Card className="p-4">
            <SectionTitle>Exécution</SectionTitle>
            <Row label="Statut">
              <StatusBadge status={s.status} /> {s.external && <span className="muted ml-2 text-xs">démarré en dehors de l'application</span>}
            </Row>
            <Row label="Disponibilité réelle">
              {s.pid ? (
                <span>
                  <HealthBadge s={s} /> {s.health.detail && <span className="muted ml-1 text-xs">{s.health.detail}</span>}
                </span>
              ) : (
                "—"
              )}
            </Row>
            <Row label="PID">
              <span className="font-mono">{s.pid ?? "—"}</span>
              {s.processCount > 1 && <span className="muted"> ({s.processCount} processus)</span>}
            </Row>
            {s.identity && <Row label="Identification">{s.identity}</Row>}
            <Row label="Temps de fonctionnement">{formatDuration(s.uptimeSecs)}</Row>
            <Row label="Dernier démarrage">{formatDateTime(s.lastStartedAt)}</Row>
            <Row label="CPU / RAM">{s.pid ? `${formatPercent(s.cpu)} · ${formatBytes(s.memory)}` : "—"}</Row>
            <Row label="Adresses d'écoute">
              <span className="font-mono text-xs">{s.listenIps.join(", ") || "—"}</span>
            </Row>
            <Row label="Ports configurés">
              <div className="flex flex-wrap gap-1.5">
                {s.configuredPorts.length
                  ? s.configuredPorts.map((p) => (
                      <span key={p.label + p.port} className="inline-flex items-center gap-1 text-xs">
                        <PortChip p={p} /> <span className="muted">{p.label}</span>
                      </span>
                    ))
                  : "—"}
              </div>
            </Row>
            <Row label="Ports réellement ouverts">
              <div className="flex flex-wrap gap-1.5 font-mono text-xs">{s.openPorts.length ? s.openPorts.map((o) => <span key={o.ip + o.port}>{o.ip}:{o.port}</span>) : "—"}</div>
            </Row>
            {deps.length > 0 && <Row label="Dépend de">{deps.join(", ")}</Row>}
            {s.systemService && <Row label="Service système">{s.systemService}</Row>}
            {s.lastError && (
              <Row label="Dernière erreur">
                <span className="text-red-700 dark:text-red-400">{s.lastError}</span>
              </Row>
            )}
            {s.unverified.length > 0 && (
              <Row label="Processus non identifiés">
                <ul className="text-xs">
                  {s.unverified.map((u) => (
                    <li key={u.pid}>
                      <span className="font-mono">{u.pid}</span> {u.name} — <span className="muted">{u.reason}</span>
                    </li>
                  ))}
                </ul>
                <p className="muted mt-1 text-xs">Ces processus ne sont jamais arrêtés par l'application.</p>
              </Row>
            )}
          </Card>

          <div className="space-y-4">
            <Card className="p-4">
              <SectionTitle>Outils</SectionTitle>
              <div className="flex flex-wrap gap-2">
                {s.webUrl && (
                  <AsyncButton icon={<ExternalLink className="h-4 w-4" />} onClick={() => run(() => api.openServiceUrl(id, false))}>
                    Ouvrir {s.webUrl}
                  </AsyncButton>
                )}
                {s.webUrlHttps && (
                  <AsyncButton icon={<ExternalLink className="h-4 w-4" />} onClick={() => run(() => api.openServiceUrl(id, true))}>
                    Ouvrir en HTTPS
                  </AsyncButton>
                )}
                {s.canTest && (
                  <AsyncButton
                    icon={<ShieldCheck className="h-4 w-4" />}
                    onClick={async () => {
                      const r = await run(() => api.testConfig(id));
                      if (r) setOutput({ title: "Test de la configuration", out: r });
                    }}
                  >
                    Tester la configuration
                  </AsyncButton>
                )}
                {s.canReload && (
                  <AsyncButton
                    icon={<RefreshCw className="h-4 w-4" />}
                    disabled={!s.pid}
                    onClick={async () => {
                      const r = await run(() => api.reload(id));
                      if (r) setOutput({ title: "Rechargement de la configuration", out: r });
                    }}
                  >
                    Recharger sans arrêt
                  </AsyncButton>
                )}
                {details?.configFile && (
                  <AsyncButton icon={<FileCog className="h-4 w-4" />} onClick={() => run(() => api.openConfigFile(id))}>
                    Ouvrir {details.configFile.split(/[\\/]/).pop()}
                  </AsyncButton>
                )}
                {details?.folders.map(([key]) => (
                  <AsyncButton key={key} icon={<FolderOpen className="h-4 w-4" />} onClick={() => run(() => api.openServiceFolder(id, key))}>
                    {FOLDER_LABEL[key] ?? key}
                  </AsyncButton>
                ))}
                <AsyncButton icon={<FolderOpen className="h-4 w-4" />} onClick={() => run(() => api.openServiceFolder(id, "capture"))}>
                  Logs capturés
                </AsyncButton>
                {cfg.kind === "postgres" && (
                  <AsyncButton
                    icon={<Stethoscope className="h-4 w-4" />}
                    onClick={async () => {
                      const r = await run(() => api.testDbConnection(id));
                      if (r) {
                        const ok = !!r.connection?.success;
                        setOutput({
                          title: "Test de connexion PostgreSQL",
                          out: { success: ok, output: `pg_isready : ${r.ready?.output ?? "indisponible"}\n\npsql : ${r.connection?.output ?? "indisponible"}` },
                        });
                      }
                    }}
                  >
                    Tester la connexion
                  </AsyncButton>
                )}
              </div>
              {cfg.kind === "postgres" && (
                <div className="mt-4 border-t border-slate-100 pt-3 dark:border-slate-800">
                  <div className="mb-1 flex items-center gap-1.5 text-sm font-medium">
                    <KeyRound className="h-4 w-4" /> Mot de passe (trousseau du système)
                  </div>
                  <PasswordField serviceId={id} />
                </div>
              )}
            </Card>

            <Card className="p-4">
              <SectionTitle
                right={
                  <button className="btn btn-ghost btn-sm" onClick={loadDetails} title="Revérifier">
                    <RefreshCw className="h-3.5 w-3.5" />
                  </button>
                }
              >
                Vérifications
              </SectionTitle>
              {!details ? (
                <div className="muted text-sm">Vérification en cours…</div>
              ) : details.validation.errors.length + details.validation.warnings.length + details.validation.info.length === 0 ? (
                <div className="flex items-center gap-2 text-sm text-green-700 dark:text-green-400">
                  <CheckCircle2 className="h-4 w-4" /> Fichiers, chemins et ports vérifiés.
                </div>
              ) : (
                <Messages {...details.validation} />
              )}
              {details?.launchPreview && (
                <div className="mt-3">
                  <div className="label">Commande de lancement (arguments séparés, sans shell)</div>
                  <pre className="overflow-x-auto whitespace-pre-wrap break-all rounded-lg bg-slate-100 p-2 font-mono text-[11px] dark:bg-slate-950">{details.launchPreview}</pre>
                </div>
              )}
              {details && details.logFiles.length > 0 && (
                <div className="mt-3">
                  <div className="label">Fichiers de logs suivis</div>
                  <ul className="space-y-0.5 font-mono text-[11px]">
                    {details.logFiles.map(([k, p]) => (
                      <li key={p} className="truncate" title={p}>
                        <span className="text-slate-400">{k}</span> {p}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </Card>
          </div>
        </div>
      )}
      {output && (
        <Modal title={output.title} onClose={() => setOutput(null)} wide footer={<button className="btn btn-default" onClick={() => { navigator.clipboard.writeText(output.out.output); toast("success", "Copié"); }}>Copier</button>}>
          <div className={`mb-2 text-sm font-medium ${output.out.success ? "text-green-700 dark:text-green-400" : "text-red-700 dark:text-red-400"}`}>{output.out.success ? "Succès" : "Échec"}</div>
          <pre className="max-h-[50vh] overflow-auto whitespace-pre-wrap rounded-lg bg-slate-100 p-3 font-mono text-xs dark:bg-slate-950">{output.out.output || "(aucune sortie)"}</pre>
        </Modal>
      )}
    </div>
  );
}
