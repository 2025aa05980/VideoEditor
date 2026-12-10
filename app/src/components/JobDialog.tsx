import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { api, events } from "../lib/api";
import type { AppError, JobRequest, JobResult, Progress } from "../lib/types";
import { isAppError } from "../lib/types";
import { formatDuration, t } from "../i18n";
import { Modal } from "./Modal";

type RunState =
  | { phase: "idle" }
  | { phase: "running"; id: string | null; progress: Progress | null; cancelling: boolean }
  | { phase: "done"; result: JobResult }
  | { phase: "failed"; error: AppError };

interface Ctx {
  run: (job: JobRequest) => Promise<JobResult | null>;
  busy: boolean;
}
const JobContext = createContext<Ctx>({ run: async () => null, busy: false });
export const useJobs = () => useContext(JobContext);

export function errorText(e: unknown): string {
  if (isAppError(e)) return t(`error.${e.code}`, { detail: e.detail ?? "" });
  return t("error.internal");
}

export function JobProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<RunState>({ phase: "idle" });
  const waiter = useRef<{ id: string | null; resolve: (r: JobResult | null) => void } | null>(null);

  useEffect(() => {
    const subs = [
      events.onProgress((p) => {
        setState((s) => (s.phase === "running" && (s.id === null || s.id === p.id) ? { ...s, id: p.id, progress: p } : s));
      }),
      events.onDone((r) => {
        if (waiter.current && (waiter.current.id === null || waiter.current.id === r.id)) {
          setState({ phase: "done", result: r });
          waiter.current.resolve(r);
          waiter.current = null;
        }
      }),
      events.onFailed((e) => {
        if (waiter.current && (waiter.current.id === null || waiter.current.id === e.id)) {
          setState({ phase: "failed", error: e });
          waiter.current.resolve(null);
          waiter.current = null;
        }
      }),
    ];
    return () => subs.forEach((p) => p.then((un) => un()));
  }, []);

  const run = useCallback(async (job: JobRequest) => {
    setState({ phase: "running", id: null, progress: null, cancelling: false });
    return new Promise<JobResult | null>((resolve) => {
      waiter.current = { id: null, resolve };
      api.startJob(job).then(
        (id) => {
          if (waiter.current) waiter.current.id = id;
          setState((s) => (s.phase === "running" ? { ...s, id } : s));
        },
        (e) => {
          setState({ phase: "failed", error: isAppError(e) ? e : { code: "internal" } });
          waiter.current = null;
          resolve(null);
        },
      );
    });
  }, []);

  const cancel = () => {
    if (state.phase === "running" && state.id) {
      setState({ ...state, cancelling: true });
      void api.cancelJob(state.id);
    }
  };
  const close = () => setState({ phase: "idle" });

  return (
    <JobContext.Provider value={{ run, busy: state.phase === "running" }}>
      {children}
      {state.phase !== "idle" && (
        <Modal
          title={state.phase === "done" ? t("job.done") : state.phase === "failed" ? (state.error.code === "cancelled" ? t("job.cancelled") : t("job.failed")) : t("job.title")}
          onClose={state.phase === "running" ? undefined : close}
        >
          {state.phase === "running" && (
            <div className="stack" aria-live="polite">
              <div>{state.progress ? t(`job.step.${state.progress.label}`) : t("common.loading")}
                {state.progress && state.progress.steps > 1 ? ` (${state.progress.step}/${state.progress.steps})` : ""}</div>
              <progress max={1} value={state.progress?.fraction ?? undefined} aria-label={t("job.title")} />
              <div className="row">
                <span>{t("job.progress", { pct: Math.floor((state.progress?.fraction ?? 0) * 100) })}</span>
                {state.progress?.eta_secs != null && <span className="muted">{t("job.eta", { time: formatDuration(Math.max(1, state.progress.eta_secs)) })}</span>}
              </div>
              <div className="row">
                <button className="danger" onClick={cancel} disabled={state.cancelling || !state.id} autoFocus>
                  {state.cancelling ? t("job.cancelling") : t("job.cancel")}
                </button>
              </div>
            </div>
          )}
          {state.phase === "done" && (
            <div className="stack">
              <div className={`statement ${state.result.estimate.quality}`}>{t(`export.statement.${state.result.estimate.quality}`)}</div>
              {state.result.fell_back_to_software && <div className="warning">{t("job.swFallback")}</div>}
              {state.result.fell_back_to_fast && <div className="warning">{t("job.fastFallback")}</div>}
              <ul className="small">
                {state.result.outputs.map((p) => (
                  <li key={p}>{t("job.savedTo", { path: p })}</li>
                ))}
              </ul>
              <div className="row"><button className="primary" onClick={close} autoFocus>{t("common.ok")}</button></div>
            </div>
          )}
          {state.phase === "failed" && (
            <div className="stack">
              {state.error.code !== "cancelled" && <div className="error" role="alert">{errorText(state.error)}</div>}
              <div className="row"><button className="primary" onClick={close} autoFocus>{t("common.ok")}</button></div>
            </div>
          )}
        </Modal>
      )}
    </JobContext.Provider>
  );
}
