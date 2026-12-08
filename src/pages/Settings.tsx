import { open, save } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen, History, RefreshCw, Rocket, Save, Upload } from "lucide-react";
import { useEffect, useState } from "react";
import { api, events } from "../api/client";
import type { AppConfig, AppInfo, BackupInfo, GeneralSettings, UpdateProgress } from "../api/types";
import { AsyncButton, Card, ConfirmDialog, Field, NumberInput, PageHeader, PathInput, SectionTitle, Select, Toggle } from "../components/ui";
import { formatBytes, formatDateTime, PROFILE_LABEL } from "../lib/format";
import { useStore } from "../lib/store";

export function Settings() {
  const { config, saveConfig, run, setConfig, toast, update, setUpdate } = useStore();
  const [confirmUpdate, setConfirmUpdate] = useState(false);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  const [g, setG] = useState<GeneralSettings | null>(config ? { ...config.general } : null);
  const [backups, setBackups] = useState<BackupInfo[]>([]);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [restore, setRestore] = useState<string | null>(null);
  const [importPath, setImportPath] = useState<string | null>(null);

  useEffect(() => {
    if (config) setG({ ...config.general });
  }, [config]);
  const loadBackups = () => api.listBackups().then(setBackups).catch(() => {});
  useEffect(() => {
    loadBackups();
    api.appInfo().then(setInfo).catch(() => {});
  }, [config]);

  useEffect(() => {
    const p = events.onUpdateProgress(setProgress);
    return () => {
      p.then((u) => u());
    };
  }, []);

  if (!config || !g) return null;
  const set = (p: Partial<GeneralSettings>) => setG({ ...g, ...p });
  const dirty = JSON.stringify(g) !== JSON.stringify(config.general);
  const applied = (c: AppConfig | undefined, msg: string) => {
    if (c) {
      setConfig(c);
      toast("success", msg);
    }
  };

  const checkUpdate = async () => {
    const u = await run(() => api.checkUpdate());
    if (u === undefined) return;
    setUpdate(u);
    if (!u) toast("success", "L'application est à jour");
  };
  const installUpdate = async () => {
    setConfirmUpdate(false);
    setProgress({ downloaded: 0, total: null });
    // En cas de succès l'application redémarre : on ne revient ici qu'en cas d'erreur.
    await run(() => api.installUpdate());
    setProgress(null);
  };
  const percent = progress?.total ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100)) : null;

  return (
    <div className="pb-10">
      <PageHeader
        title="Paramètres"
        subtitle="Les paramètres sont enregistrés automatiquement dans un fichier JSON local, avec sauvegarde de chaque version."
        actions={
          <AsyncButton variant="primary" disabled={!dirty} icon={<Save className="h-4 w-4" />} onClick={async () => { if (await saveConfig({ ...config, general: g })) toast("success", "Paramètres enregistrés"); }}>
            Enregistrer
          </AsyncButton>
        }
      />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
        <Card className="p-5">
          <SectionTitle>Profil d'environnement</SectionTitle>
          <div className="flex flex-wrap gap-2">
            {Object.keys(config.profiles).map((p) => (
              <AsyncButton
                key={p}
                variant={config.activeProfile === p ? "primary" : "default"}
                onClick={async () => applied(await run(() => api.setActiveProfile(p)), `Profil « ${PROFILE_LABEL[p] ?? p} » activé`)}
              >
                {PROFILE_LABEL[p] ?? p} <span className="text-xs opacity-70">({config.profiles[p].services.length})</span>
              </AsyncButton>
            ))}
          </div>
          <p className="muted mt-2 text-xs">Chaque profil possède sa propre liste de services. Changer de profil n'arrête aucun service en cours d'exécution.</p>
        </Card>

        <Card className="p-5">
          <SectionTitle>Apparence et modules</SectionTitle>
          <div className="space-y-3">
            <Field label="Thème">
              <Select
                value={g.theme}
                onChange={(v) => set({ theme: v })}
                options={[
                  { value: "system", label: "Selon le système" },
                  { value: "light", label: "Clair" },
                  { value: "dark", label: "Sombre" },
                ]}
              />
            </Field>
            <Toggle checked={g.postgresModuleEnabled} onChange={(v) => set({ postgresModuleEnabled: v })} label="Module PostgreSQL" description="Active la gestion des instances PostgreSQL." />
            <Toggle checked={g.notifications} onChange={(v) => set({ notifications: v })} label="Notifications système" description="Erreurs, plantages, démarrages et arrêts." />
          </div>
        </Card>

        <Card className="p-5">
          <SectionTitle>Démarrage et fermeture</SectionTitle>
          <div className="space-y-2">
            <Toggle checked={g.launchAtLogin} onChange={(v) => set({ launchAtLogin: v })} label="Lancer l'application à l'ouverture de session" description="L'application démarre réduite dans la zone de notification." />
            <Toggle checked={g.autostartServicesOnLaunch} onChange={(v) => set({ autostartServicesOnLaunch: v })} label="Démarrer les services « démarrage automatique » au lancement" />
            <Toggle checked={g.minimizeToTray} onChange={(v) => set({ minimizeToTray: v })} label="Réduire dans la zone de notification à la fermeture de la fenêtre" description="Les services continuent de fonctionner." />
            <Toggle checked={g.stopServicesOnExit} onChange={(v) => set({ stopServicesOnExit: v })} label="Arrêter les services en quittant l'application" description="Désactivé par défaut : les services restent actifs indépendamment de l'application." />
          </div>
        </Card>

        <Card className="p-5">
          <SectionTitle>Surveillance et logs</SectionTitle>
          <div className="grid grid-cols-2 gap-4">
            <Field label="Intervalle de surveillance (ms)" hint="Minimum 500 ms. Plus élevé = moins de CPU.">
              <NumberInput value={g.monitorIntervalMs} onChange={(v) => set({ monitorIntervalMs: v ?? 2000 })} min={500} />
            </Field>
            <div />
            <Field label="Rotation à partir de (Mo)">
              <NumberInput value={g.logRotateSizeMb} onChange={(v) => set({ logRotateSizeMb: v ?? 10 })} min={1} />
            </Field>
            <Field label="Archives conservées">
              <NumberInput value={g.logRotateKeep} onChange={(v) => set({ logRotateKeep: v ?? 5 })} min={1} max={50} />
            </Field>
          </div>
          <div className="mt-4">
            <Field label="Éditeur pour les fichiers de configuration" hint="Vide : éditeur de texte par défaut du système.">
              <PathInput value={g.editorPath} onChange={(v) => set({ editorPath: v })} allowApp={navigator.userAgent.includes("Mac")} />
            </Field>
          </div>
        </Card>

        <Card className="p-5">
          <SectionTitle>Importation / exportation</SectionTitle>
          <div className="flex flex-wrap gap-2">
            <AsyncButton
              icon={<Download className="h-4 w-4" />}
              onClick={async () => {
                const p = await save({ defaultPath: "cio-server-manager.json", filters: [{ name: "JSON", extensions: ["json"] }] });
                if (p) await run(() => api.exportConfig(p), "Configuration exportée (sans informations sensibles)");
              }}
            >
              Exporter
            </AsyncButton>
            <AsyncButton
              icon={<Upload className="h-4 w-4" />}
              onClick={async () => {
                const p = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
                if (typeof p === "string") setImportPath(p);
              }}
            >
              Importer…
            </AsyncButton>
            <AsyncButton icon={<FolderOpen className="h-4 w-4" />} onClick={() => run(() => api.openDataDir())}>
              Dossier de l'application
            </AsyncButton>
          </div>
          <p className="muted mt-2 text-xs">Les mots de passe (trousseau) et les variables sensibles ne sont jamais exportés.</p>
          {info && (
            <p className="muted mt-3 font-mono text-[11px]">
              v{info.version} · {info.os}/{info.arch} · {info.dataDir}
            </p>
          )}
        </Card>

        <Card className="p-5">
          <SectionTitle>Mises à jour</SectionTitle>
          {update ? (
            <div className="rounded-lg border border-blue-200 bg-blue-50 p-3 text-sm dark:border-blue-900 dark:bg-blue-950/40">
              <p className="font-medium">
                Version {update.version} disponible <span className="muted font-normal">(installée : {update.currentVersion})</span>
              </p>
              {update.date && <p className="muted text-xs">Publiée le {formatDateTime(update.date)}</p>}
              {update.notes && <p className="mt-2 max-h-40 overflow-auto whitespace-pre-wrap text-xs">{update.notes}</p>}
            </div>
          ) : (
            <p className="muted text-sm">{info ? `Version installée : ${info.version}` : "—"}</p>
          )}
          {progress && (
            <div className="mt-3">
              <div className="h-1.5 overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800">
                <div className="h-full bg-blue-600 transition-all" style={{ width: `${percent ?? 100}%` }} />
              </div>
              <p className="muted mt-1 text-xs">
                Téléchargement… {formatBytes(progress.downloaded)}
                {progress.total ? ` / ${formatBytes(progress.total)}` : ""}
              </p>
            </div>
          )}
          <div className="mt-3 flex flex-wrap gap-2">
            <AsyncButton icon={<RefreshCw className="h-4 w-4" />} disabled={!!progress} onClick={checkUpdate}>
              Rechercher une mise à jour
            </AsyncButton>
            {update && (
              <AsyncButton variant="primary" icon={<Rocket className="h-4 w-4" />} disabled={!!progress} onClick={async () => setConfirmUpdate(true)}>
                Installer et redémarrer
              </AsyncButton>
            )}
          </div>
          <div className="mt-3">
            <Toggle checked={g.checkUpdatesOnLaunch} onChange={(v) => set({ checkUpdatesOnLaunch: v })} label="Rechercher les mises à jour au lancement" description="L'installation n'a jamais lieu sans votre confirmation." />
          </div>
        </Card>

        <Card className="p-5">
          <SectionTitle>
            <span className="flex items-center gap-1.5">
              <History className="h-4 w-4" /> Sauvegardes automatiques
            </span>
          </SectionTitle>
          {backups.length === 0 ? (
            <p className="muted text-sm">Aucune sauvegarde pour le moment.</p>
          ) : (
            <ul className="max-h-64 divide-y divide-slate-100 overflow-auto text-sm dark:divide-slate-800">
              {backups.map((b) => (
                <li key={b.fileName} className="flex items-center justify-between gap-2 py-1.5">
                  <span>
                    {formatDateTime(b.createdAt)} <span className="muted text-xs">· {formatBytes(b.size)}</span>
                  </span>
                  <button className="btn btn-default btn-sm" onClick={() => setRestore(b.fileName)}>
                    Restaurer
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Card>
      </div>
      {restore && (
        <ConfirmDialog
          title="Restaurer une sauvegarde"
          confirmLabel="Restaurer"
          message="La configuration actuelle sera remplacée (elle-même sauvegardée auparavant). Les services en cours d'exécution ne sont pas arrêtés."
          onCancel={() => setRestore(null)}
          onConfirm={async () => {
            const f = restore;
            setRestore(null);
            applied(await run(() => api.restoreBackup(f)), "Configuration restaurée");
            loadBackups();
          }}
        />
      )}
      {confirmUpdate && update && (
        <ConfirmDialog
          title={`Installer la version ${update.version}`}
          confirmLabel="Installer et redémarrer"
          message={
            config.general.stopServicesOnExit
              ? "L'application va redémarrer. L'option « Arrêter les services en quittant » est active : les services administrés seront arrêtés."
              : "L'application va redémarrer. Les services en cours d'exécution ne sont pas arrêtés."
          }
          onCancel={() => setConfirmUpdate(false)}
          onConfirm={installUpdate}
        />
      )}
      {importPath && (
        <ConfirmDialog
          title="Importer une configuration"
          confirmLabel="Importer"
          message={<p>La configuration actuelle sera remplacée par <span className="font-mono">{importPath}</span>. Une sauvegarde de l'actuelle est conservée.</p>}
          onCancel={() => setImportPath(null)}
          onConfirm={async () => {
            const p = importPath;
            setImportPath(null);
            applied(await run(() => api.importConfig(p)), "Configuration importée");
          }}
        />
      )}
    </div>
  );
}
