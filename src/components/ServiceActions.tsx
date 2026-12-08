import { FileText, Play, RotateCw, Settings2, Skull, Square } from "lucide-react";
import { useState } from "react";
import { api } from "../api/client";
import type { ServiceView } from "../api/types";
import { useStore } from "../lib/store";
import { AsyncButton, ConfirmDialog } from "./ui";

/** Boutons Démarrer / Arrêter / Redémarrer / Configuration / Logs (+ arrêt forcé en dernier recours). */
export function ServiceActions({ s, compact }: { s: ServiceView; compact?: boolean }) {
  const { run, navigate } = useStore();
  const [confirmForce, setConfirmForce] = useState(false);
  const busy = s.status === "starting" || s.status === "stopping";
  const running = s.pid != null;
  const size = compact ? "sm" : undefined;
  const disabledReason = !s.moduleEnabled ? "Module désactivé dans les paramètres" : !s.enabled ? "Service désactivé" : undefined;

  return (
    <div className="flex flex-wrap items-center gap-1.5" onClick={(e) => e.stopPropagation()}>
      <AsyncButton
        size={size}
        variant="success"
        title={disabledReason ?? "Démarrer"}
        disabled={running || busy || !!disabledReason}
        icon={<Play className="h-3.5 w-3.5" />}
        onClick={() => run(() => api.start(s.id), `Démarrage de « ${s.name} » demandé`)}
      >
        {!compact && "Démarrer"}
      </AsyncButton>
      <AsyncButton
        size={size}
        title="Arrêter proprement"
        disabled={!running || s.status === "stopping"}
        icon={<Square className="h-3.5 w-3.5" />}
        onClick={() => run(() => api.stop(s.id), `Arrêt de « ${s.name} » demandé`)}
      >
        {!compact && "Arrêter"}
      </AsyncButton>
      <AsyncButton
        size={size}
        title="Redémarrer"
        disabled={busy || !!disabledReason}
        icon={<RotateCw className="h-3.5 w-3.5" />}
        onClick={() => run(() => api.restart(s.id), `Redémarrage de « ${s.name} » demandé`)}
      >
        {!compact && "Redémarrer"}
      </AsyncButton>
      <button className={`btn btn-default ${compact ? "btn-sm" : ""}`} title="Configuration" onClick={() => navigate({ page: "edit", id: s.id })}>
        <Settings2 className="h-3.5 w-3.5" />
        {!compact && "Configuration"}
      </button>
      <button className={`btn btn-default ${compact ? "btn-sm" : ""}`} title="Logs" onClick={() => navigate({ page: "service", id: s.id, tab: "logs" })}>
        <FileText className="h-3.5 w-3.5" />
        {!compact && "Logs"}
      </button>
      {s.canForceStop && (
        <button className={`btn btn-danger ${compact ? "btn-sm" : ""}`} title="Arrêt forcé (dernier recours)" onClick={() => setConfirmForce(true)}>
          <Skull className="h-3.5 w-3.5" />
          {!compact && "Forcer l'arrêt"}
        </button>
      )}
      {confirmForce && (
        <ConfirmDialog
          danger
          title={`Arrêt forcé de « ${s.name} »`}
          confirmLabel="Forcer l'arrêt"
          requireText={s.kind === "fourd" || s.kind === "postgres" ? "FORCER" : undefined}
          message={
            <>
              <p>
                L'arrêt propre n'a pas abouti. Un arrêt forcé termine immédiatement le processus <span className="font-mono">{s.pid}</span>
                {s.processCount > 1 && <> et ses {s.processCount - 1} processus enfant(s)</>}.
              </p>
              {(s.kind === "fourd" || s.kind === "postgres") && (
                <p className="rounded-lg bg-red-50 p-2 text-red-800 dark:bg-red-950 dark:text-red-300">
                  Risque d'altération des données : les écritures en cours ne seront pas terminées. {s.kind === "fourd" ? "Vérifiez qu'aucun utilisateur n'est connecté et privilégiez QUIT 4D." : "PostgreSQL effectuera une récupération au prochain démarrage."}
                </p>
              )}
            </>
          }
          onCancel={() => setConfirmForce(false)}
          onConfirm={() => {
            setConfirmForce(false);
            run(() => api.forceStop(s.id, true), "Arrêt forcé envoyé");
          }}
        />
      )}
    </div>
  );
}
