import { useCallback, useEffect, useRef, useState } from "react";
import downloadIcon from "../assets/icons/ui/download.svg";
import SvgIcon from "../components/SvgIcon";
import { stopGame } from "../api/commands/games";
import { taskAction } from "../api/commands/tasks";
import { translate, useI18n } from "../i18n";
import { useLauncher } from "../state/launcher";
import type { GameSessionInfo, TaskInfo } from "@mcugl/plugin-sdk/generated";
import "./TopStatusButtons.css";

type StatusKey = "games" | "tasks";

/** 与 TopStatusButtons.css 的淡出时长保持一致。 */
const EXIT_MS = 140;

/** 这些状态的任务已经结束，不再计入活动下载任务。 */
const TERMINAL_TASKS = new Set(["succeeded", "failed", "cancelled"]);

const TASK_ACTION_KEYS = ["pause", "resume", "retry", "cancel", "delete"] as const;

function statusText(value: string): string {
  const key = `topStatus.status.${value}`;
  const text = translate(key);
  return text === key ? value : text;
}

function phaseText(phase: string): string {
  const key = `topStatus.phase.${phase}`;
  const text = translate(key);
  return text === key ? phase : text;
}

function formatTaskError(message: string): string {
  const reqwestMatch = message.match(/error sending request for url \(([^)]+)\)/i);
  if (reqwestMatch) {
    try {
      const host = new URL(reqwestMatch[1]).host;
      return translate("topStatus.errorConnectHost", { host });
    } catch {
      return translate("topStatus.errorNetworkUrl", { url: reqwestMatch[1] });
    }
  }
  if (/timed out|timeout/i.test(message)) {
    return translate("topStatus.errorTimeout");
  }
  return message;
}

function taskPercent(task: TaskInfo): number | null {
  const progress = task.progress;
  const total = progress?.total;
  if (!progress || total == null || total <= 0) return null;
  const raw = Math.min(100, Math.max(0, Math.round((progress.completed / total) * 100)));
  if (task.status !== "succeeded" && raw >= 100) return 99;
  return raw;
}

/**
 * 顶栏右侧（三键左侧）常驻状态入口（对齐 Modrinth App）：
 * 左：圆形下载任务按钮；右：胶囊形正在运行的实例状态按钮。
 */
export default function TopStatus() {
  const { games, tasks, instances, refreshGames, refreshTasks } = useLauncher();
  const { t } = useI18n();
  const rootRef = useRef<HTMLDivElement>(null);

  const runningGames = games.filter((game) => game.status === "running");
  const activeTasks = tasks.filter(
    (task) =>
      !TERMINAL_TASKS.has(task.status) ||
      task.phase === "recoveryFailed" ||
      task.phase === "restoring",
  );

  const [open, setOpen] = useState<StatusKey | null>(null);
  const [closing, setClosing] = useState(false);
  const [busy, setBusy] = useState("");
  const [status, setStatus] = useState("");
  const closeTimer = useRef<number | null>(null);
  const pendingOpen = useRef<StatusKey | null | undefined>(undefined);

  const clearCloseTimer = useCallback(() => {
    if (closeTimer.current === null) return;
    window.clearTimeout(closeTimer.current);
    closeTimer.current = null;
  }, []);

  const closePanel = useCallback(
    (next: StatusKey | null) => {
      if (open === null) {
        if (next !== null) setOpen(next);
        return;
      }

      pendingOpen.current = next;
      if (closing) return;

      setClosing(true);
      clearCloseTimer();
      closeTimer.current = window.setTimeout(() => {
        closeTimer.current = null;
        const value = pendingOpen.current;
        pendingOpen.current = undefined;
        setClosing(false);
        setOpen(value === undefined ? null : value);
      }, EXIT_MS);
    },
    [open, closing, clearCloseTimer],
  );

  useEffect(() => clearCloseTimer, [clearCloseTimer]);

  // 点浮窗外面或按 Esc 关闭。
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) closePanel(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") closePanel(null);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open, closePanel]);

  const title = open === "games" ? t("topStatus.runningInstances") : t("topStatus.downloadTasks");

  const toggle = (key: StatusKey) => {
    setStatus("");
    if (key === "games") void refreshGames();
    else void refreshTasks();
    closePanel(open === key ? null : key);
  };

  const instanceName = (id: string) =>
    instances?.items.find((item) => item.id === id)?.displayName ?? id;

  const gamesLabel =
    runningGames.length === 0
      ? t("topStatus.noRunningInstances")
      : runningGames.length === 1
        ? instanceName(runningGames[0].instanceId)
        : t("topStatus.runningCount", { count: runningGames.length });

  const closeGame = async (game: GameSessionInfo) => {
    setBusy(`stop:${game.sessionId}`);
    setStatus("");
    try {
      const result = await stopGame(game.sessionId);
      await refreshGames();
      setStatus(result.message);
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy("");
    }
  };

  const actTask = async (task: TaskInfo, action: string) => {
    setBusy(`${task.id}:${action}`);
    setStatus("");
    try {
      const result = await taskAction(task.id, action);
      await refreshTasks();
      setStatus(result.message);
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy("");
    }
  };

  return (
    <div ref={rootRef} className="top-status">
      <div className="top-status-bar">
        <button
          type="button"
          className={`top-status-tasks-btn${open === "tasks" ? " is-open" : ""}${
            activeTasks.length > 0 ? " has-active" : ""
          }`}
          data-tip={
            activeTasks.length > 0
              ? t("topStatus.downloadTasksCount", { count: activeTasks.length })
              : t("topStatus.downloadTasks")
          }
          data-tip-side="bottom"
          aria-label={t("topStatus.downloadTasks")}
          aria-haspopup="dialog"
          aria-expanded={open === "tasks"}
          onClick={() => toggle("tasks")}
        >
          <SvgIcon src={downloadIcon} className="top-status-tasks-icon" />
          {activeTasks.length > 0 ? <span className="top-status-badge-dot" aria-hidden="true" /> : null}
        </button>

        <button
          type="button"
          className={`top-status-games-pill${open === "games" ? " is-open" : ""}${
            runningGames.length > 0 ? " is-running" : ""
          }`}
          aria-label={t("topStatus.runningInstances")}
          aria-haspopup="dialog"
          aria-expanded={open === "games"}
          onClick={() => toggle("games")}
        >
          <span
            className={`top-status-dot${runningGames.length > 0 ? " is-running" : ""}`}
            aria-hidden="true"
          />
          <span className="top-status-games-label">{gamesLabel}</span>
        </button>
      </div>

      {open ? (
        <div
          key={open}
          className={`top-status-popover${closing ? " is-closing" : ""}`}
          role="dialog"
          aria-label={title}
        >
          {open === "games" ? (
            runningGames.length === 0 ? (
              <p className="top-status-empty">{t("topStatus.noRunningEmpty")}</p>
            ) : (
              <div className="top-status-list">
                {runningGames.map((game) => (
                  <article className="top-status-item" key={game.sessionId}>
                    <div className="top-status-item-head">
                      <span className="top-status-item-name">{instanceName(game.instanceId)}</span>
                      <span className="top-status-pill">{t("topStatus.running")}</span>
                    </div>
                    <span className="top-status-meta">
                      {game.pid === null ? t("topStatus.pidUnknown") : t("topStatus.pidValue", { pid: game.pid })}
                    </span>
                    <div className="top-status-actions">
                      <button
                        type="button"
                        className="top-status-action"
                        disabled={busy !== ""}
                        onClick={() => void closeGame(game)}
                      >
                        {t("topStatus.stopGame")}
                      </button>
                    </div>
                  </article>
                ))}
              </div>
            )
          ) : activeTasks.length === 0 ? (
            <p className="top-status-empty">{t("topStatus.noTasksEmpty")}</p>
          ) : (
            <div className="top-status-list">
              {activeTasks.map((task) => {
                const percent = taskPercent(task);
                const isActive =
                  task.status === "running" || task.status === "queued" || task.phase === "restoring";
                const showIndeterminate = isActive && percent === null;
                const actions = TASK_ACTION_KEYS.filter((key) =>
                  task.allowedActions.includes(key),
                );
                return (
                  <article className="top-status-item" key={task.id}>
                    <div className="top-status-item-head">
                      <span className="top-status-item-name">{task.name}</span>
                      <span className="top-status-pill">
                        {task.phase === "restoring" ? t("topStatus.restoring") : statusText(task.status)}
                      </span>
                    </div>
                    <span className="top-status-meta">
                      {phaseText(task.phase)}
                      {percent === null
                        ? ""
                        : task.status === "running" &&
                            task.progress &&
                            task.progress.total != null &&
                            task.progress.completed >= task.progress.total
                          ? t("topStatus.verifyingSuffix")
                          : ` · ${percent}%`}
                    </span>
                    {percent !== null ? (
                      <div className="top-status-track" aria-hidden="true">
                        <span className="top-status-fill" style={{ width: `${percent}%` }} />
                      </div>
                    ) : showIndeterminate ? (
                      <div className="top-status-track" aria-hidden="true">
                        <span className="top-status-fill is-indeterminate" />
                      </div>
                    ) : null}
                    {task.error ? (
                      <p className="top-status-error">{formatTaskError(task.error.message)}</p>
                    ) : null}
                    {actions.length > 0 ? (
                      <div className="top-status-actions">
                        {actions.map((actionKey) => (
                          <button
                            key={actionKey}
                            type="button"
                            className="top-status-action"
                            disabled={busy !== ""}
                            onClick={() => void actTask(task, actionKey)}
                          >
                            {t(`topStatus.actions.${actionKey}`)}
                          </button>
                        ))}
                      </div>
                    ) : null}
                  </article>
                );
              })}
            </div>
          )}

          {status ? (
            <p className="top-status-result" role="status">
              {status}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
