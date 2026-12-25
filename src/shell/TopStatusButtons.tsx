import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import chevronDownIcon from "../assets/icons/ui/chevron-down.svg";
import closeIcon from "../assets/icons/ui/close.svg";
import cubeIcon from "../assets/icons/ui/cube.svg";
import downloadIcon from "../assets/icons/ui/download.svg";
import pauseIcon from "../assets/icons/ui/pause.svg";
import playIcon from "../assets/icons/ui/play.svg";
import refreshIcon from "../assets/icons/ui/refresh.svg";
import trashIcon from "../assets/icons/ui/trash.svg";
import SvgIcon from "../components/SvgIcon";
import { stopGame } from "../api/commands/games";
import { taskAction } from "../api/commands/tasks";
import { translate, useI18n } from "../i18n";
import { deriveLaunchPresentation } from "../pages/home/launchFeedback";
import { useLauncher } from "../state/launcher";
import { useAlwaysShowTasksButton } from "./tasksButtonPreference";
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

function taskKindLabel(task: TaskInfo): string {
  const k = task.kind.toLowerCase();
  if (k.includes("vanilla") || k.includes("instance")) return translate("topStatus.kind.vanilla");
  if (k.includes("loader") || k.includes("fabric") || k.includes("forge") || k.includes("quilt")) {
    return translate("topStatus.kind.loader");
  }
  if (k.includes("pack") || k.includes("modpack")) return translate("topStatus.kind.modpack");
  if (k.includes("content") || k.includes("mod") || k.includes("resource") || k.includes("shader")) {
    return translate("topStatus.kind.content");
  }
  return translate("topStatus.kind.default");
}

function formatRelativeTime(iso: string): string {
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return translate("topStatus.timeJustNow");
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return translate("topStatus.timeMinutesAgo", { count: mins });
  const hours = Math.floor(mins / 60);
  if (hours < 24) return translate("topStatus.timeHoursAgo", { count: hours });
  const days = Math.floor(hours / 24);
  return translate("topStatus.timeDaysAgo", { count: days });
}

function isInstanceInstallTask(task: TaskInfo): boolean {
  const k = task.kind.toLowerCase();
  return k.includes("vanilla") || k.includes("loader") || k.includes("pack") || k.includes("instance");
}

function formatTaskDisplayName(raw: string): string {
  const cleaned = raw
    .replace(/^(?:安装|下载)(?:模组|资源包|光影包|光影|数据包|整合包|原版|加载器)?\s*(?:\[[^\]]+\]\s*)?/u, "")
    .trim();
  return cleaned.length > 0 ? cleaned : raw;
}

function isFailedTask(task: TaskInfo): boolean {
  return task.status === "failed" || task.phase === "recoveryFailed";
}

function TargetArrowIcon() {
  return (
    <svg className="top-status-target-arrow" viewBox="0 0 14 14" fill="none" aria-hidden="true">
      <path
        d="M2.2 7H11.2M8 3.8L11.4 7L8 10.2"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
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
  const alwaysShowTasksButton = useAlwaysShowTasksButton();
  const rootRef = useRef<HTMLDivElement>(null);

  const runningGames = games.filter((game) => game.status === "running");
  const launchingGames = games.filter(
    (game) => game.status === "preparing" || game.status === "starting",
  );
  const activeLaunchTasks = tasks.filter(
    (task) =>
      task.kind === "launch" &&
      (task.status === "queued" || task.status === "running" || task.status === "cancelling"),
  );
  const [dismissedTaskIds, setDismissedTaskIds] = useState<string[]>([]);
  const [inProgressCollapsed, setInProgressCollapsed] = useState(false);
  const [completedCollapsed, setCompletedCollapsed] = useState(false);

  const nonLaunchTasks = tasks.filter(
    (task) => task.kind !== "launch" && !dismissedTaskIds.includes(task.id),
  );
  const activeTasks = nonLaunchTasks.filter(
    (task) =>
      !TERMINAL_TASKS.has(task.status) ||
      task.phase === "recoveryFailed" ||
      task.phase === "restoring",
  );
  const completedTasks = nonLaunchTasks
    .filter(
      (task) =>
        TERMINAL_TASKS.has(task.status) &&
        task.phase !== "recoveryFailed" &&
        task.phase !== "restoring",
    )
    .sort((a, b) => Date.parse(b.updatedAt || b.createdAt) - Date.parse(a.updatedAt || a.createdAt));

  // 计算当前启动中实例的进度（从点击启动到窗口出现前），用于在右上角胶囊按钮内全高填充显示
  const lastLaunchProgressRef = useRef<Map<string, number>>(new Map());
  const primaryLaunchingGame = launchingGames[0];
  const primaryLaunchTask = primaryLaunchingGame
    ? activeLaunchTasks.find((task) => task.instanceId === primaryLaunchingGame.instanceId)
    : activeLaunchTasks[0];
  const isLaunchingGame = Boolean(primaryLaunchingGame || primaryLaunchTask);

  let launchProgress = 0;
  let launchDetail = "";
  if (isLaunchingGame) {
    const progressKey =
      primaryLaunchingGame?.sessionId ?? primaryLaunchTask?.id ?? "__launch__";
    const prevProgress = lastLaunchProgressRef.current.get(progressKey) ?? 16;
    const presentation = deriveLaunchPresentation(
      primaryLaunchTask,
      primaryLaunchingGame,
      primaryLaunchTask?.status === "cancelling",
      prevProgress,
    );
    launchProgress = Math.max(prevProgress, Math.min(96, presentation.targetProgress));
    lastLaunchProgressRef.current.set(progressKey, launchProgress);
    launchDetail = presentation.detail;
  } else if (lastLaunchProgressRef.current.size > 0) {
    lastLaunchProgressRef.current.clear();
  }

  // 有实例处于启动过程时保持高频轮询，确保切到其他页面也能实时更新右上角进度条
  useEffect(() => {
    if (!isLaunchingGame) return;
    let inFlight = false;
    const timer = window.setInterval(() => {
      if (inFlight) return;
      inFlight = true;
      void Promise.allSettled([refreshGames(), refreshTasks()]).finally(() => {
        inFlight = false;
      });
    }, 400);
    return () => window.clearInterval(timer);
  }, [isLaunchingGame, refreshGames, refreshTasks]);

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

  const gamesMeasureRef = useRef<HTMLSpanElement>(null);
  const [gamesPillWidth, setGamesPillWidth] = useState<number | null>(null);
  const [gamesPillAnimate, setGamesPillAnimate] = useState(false);

  const launchingInstanceId =
    primaryLaunchingGame?.instanceId ?? primaryLaunchTask?.instanceId ?? null;

  const gamesLabel =
    isLaunchingGame && runningGames.length === 0
      ? launchingInstanceId
        ? instanceName(launchingInstanceId)
        : launchDetail || t("topStatus.runningInstances")
      : runningGames.length === 0
        ? t("topStatus.noRunningInstances")
        : runningGames.length === 1 && !isLaunchingGame
          ? instanceName(runningGames[0].instanceId)
          : t("topStatus.runningCount", {
              count: runningGames.length + (isLaunchingGame ? 1 : 0),
            });

  // 测量胶囊按钮内容自然宽度，配合 CSS width 过渡实现平滑伸缩动画
  useLayoutEffect(() => {
    const el = gamesMeasureRef.current;
    if (!el) return;
    const nextWidth = Math.min(220, Math.ceil(el.getBoundingClientRect().width) + 2);
    setGamesPillWidth((prev) => {
      if (prev !== null && prev !== nextWidth) {
        setGamesPillAnimate(true);
      }
      return nextWidth;
    });
  }, [gamesLabel]);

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
      if (action !== "delete") {
        setStatus(result.message);
      }
    } catch (error) {
      if (action === "delete") {
        setDismissedTaskIds((prev) => (prev.includes(task.id) ? prev : [...prev, task.id]));
      } else {
        setStatus(error instanceof Error ? error.message : String(error));
      }
    } finally {
      setBusy("");
    }
  };

  const removeCompletedTask = async (task: TaskInfo) => {
    if (task.allowedActions.includes("delete")) {
      await actTask(task, "delete");
    } else {
      setDismissedTaskIds((prev) => (prev.includes(task.id) ? prev : [...prev, task.id]));
    }
  };

  const clearAllCompleted = async () => {
    if (completedTasks.length === 0 || busy !== "") return;
    setBusy("clear-all");
    setStatus("");
    try {
      const deletable = completedTasks.filter((task) => task.allowedActions.includes("delete"));
      const localOnly = completedTasks
        .filter((task) => !task.allowedActions.includes("delete"))
        .map((task) => task.id);
      if (deletable.length > 0) {
        const results = await Promise.allSettled(
          deletable.map((task) => taskAction(task.id, "delete")),
        );
        const failedIds = deletable
          .filter((_, idx) => results[idx]?.status === "rejected")
          .map((task) => task.id);
        if (failedIds.length > 0) localOnly.push(...failedIds);
        await refreshTasks();
      }
      if (localOnly.length > 0) {
        setDismissedTaskIds((prev) => Array.from(new Set([...prev, ...localOnly])));
      }
    } finally {
      setBusy("");
    }
  };

  const showTasksButton =
    alwaysShowTasksButton ||
    activeTasks.length > 0 ||
    completedTasks.length > 0 ||
    open === "tasks";

  return (
    <div ref={rootRef} className="top-status">
      <div className="top-status-bar">
        {showTasksButton ? (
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
        ) : null}

        <button
          type="button"
          className={`top-status-games-pill${open === "games" ? " is-open" : ""}${
            runningGames.length > 0 ? " is-running" : ""
          }${isLaunchingGame ? " is-launching" : ""}${
            gamesPillAnimate ? " is-width-animated" : ""
          }`}
          style={gamesPillWidth !== null ? { width: `${gamesPillWidth}px` } : undefined}
          aria-label={t("topStatus.runningInstances")}
          aria-haspopup="dialog"
          aria-expanded={open === "games"}
          onClick={() => toggle("games")}
        >
          <span ref={gamesMeasureRef} className="top-status-games-measure" aria-hidden="true">
            <span className="top-status-dot" />
            <span>{gamesLabel}</span>
          </span>
          {isLaunchingGame ? (
            <span
              className="top-status-games-progress"
              style={{ width: `${launchProgress}%` }}
              aria-hidden="true"
            />
          ) : null}
          <span
            className={`top-status-dot${
              runningGames.length > 0
                ? " is-running"
                : isLaunchingGame
                  ? " is-launching"
                  : ""
            }`}
            aria-hidden="true"
          />
          <span className="top-status-games-label">{gamesLabel}</span>
        </button>
      </div>

      {open ? (
        <div
          key={open}
          className={`top-status-popover${open === "tasks" ? " is-tasks-panel" : ""}${closing ? " is-closing" : ""}`}
          role="dialog"
          aria-label={title}
        >
          {open === "games" ? (
            runningGames.length === 0 && launchingGames.length === 0 ? (
              <p className="top-status-empty">{t("topStatus.noRunningEmpty")}</p>
            ) : (
              <div className="top-status-list">
                {launchingGames.map((game) => (
                  <article className="top-status-item" key={game.sessionId}>
                    <div className="top-status-item-head">
                      <span className="top-status-item-name">{instanceName(game.instanceId)}</span>
                      <span className="top-status-pill">{launchProgress}%</span>
                    </div>
                    {launchDetail ? (
                      <span className="top-status-meta">{launchDetail}</span>
                    ) : null}
                  </article>
                ))}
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
          ) : (
            <div className="top-status-tasks-panel">
              <header className="top-status-tasks-header">
                <h3 className="top-status-tasks-title">{t("topStatus.tasksTitle")}</h3>
              </header>

              <div className="top-status-tasks-body">
                {activeTasks.length === 0 && completedTasks.length === 0 ? (
                  <p className="top-status-empty">{t("topStatus.noTasksEmpty")}</p>
                ) : (
                  <>
                    {activeTasks.length > 0 ? (
                      <section className="top-status-group">
                        <div className="top-status-group-head">
                          <button
                            type="button"
                            className="top-status-group-toggle"
                            aria-expanded={!inProgressCollapsed}
                            onClick={() => setInProgressCollapsed((v) => !v)}
                          >
                            <SvgIcon
                              src={chevronDownIcon}
                              className={`top-status-group-chevron${inProgressCollapsed ? " is-collapsed" : ""}`}
                            />
                            <span>{t("topStatus.inProgressGroup")}</span>
                          </button>
                        </div>

                        {!inProgressCollapsed ? (
                          <div className="top-status-task-rows">
                            {activeTasks.map((task) => {
                              const percent = taskPercent(task);
                              const failed = isFailedTask(task);
                              const isActive =
                                !failed &&
                                (task.status === "running" ||
                                  task.status === "queued" ||
                                  task.phase === "restoring");
                              const showIndeterminate = isActive && percent === null;
                              const targetName = task.instanceId ? instanceName(task.instanceId) : "";
                              const fallbackSub =
                                task.phase === "recoveryFailed" ? "" : phaseText(task.phase);
                              const errorTip = task.error
                                ? formatTaskError(task.error.message)
                                : undefined;
                              const actions = TASK_ACTION_KEYS.filter(
                                (key) => key !== "delete" && task.allowedActions.includes(key),
                              );
                              return (
                                <article className="top-status-task-row is-active" key={task.id}>
                                  <div
                                    className={`top-status-task-badge${failed ? " is-failed" : " is-active"}`}
                                    aria-hidden="true"
                                  >
                                    <SvgIcon src={isInstanceInstallTask(task) ? cubeIcon : downloadIcon} />
                                  </div>
                                  <div
                                    className="top-status-task-main"
                                    data-tip={failed ? errorTip : undefined}
                                    data-tip-side="left"
                                  >
                                    <div className={`top-status-task-name${failed ? " is-failed" : ""}`}>
                                      {formatTaskDisplayName(task.name)}
                                    </div>
                                    <div className="top-status-task-sub">
                                      {targetName ? (
                                        <>
                                          <TargetArrowIcon />
                                          <span className="top-status-sub-text">{targetName}</span>
                                        </>
                                      ) : fallbackSub ? (
                                        <span className="top-status-sub-text">{fallbackSub}</span>
                                      ) : null}
                                      {!failed && percent !== null ? (
                                        <>
                                          {targetName || fallbackSub ? (
                                            <span className="top-status-sub-dot" aria-hidden="true" />
                                          ) : null}
                                          <span className="top-status-sub-pct">
                                            {task.status === "running" &&
                                            task.progress &&
                                            task.progress.total != null &&
                                            task.progress.completed >= task.progress.total
                                              ? t("topStatus.verifyingSuffix").replace(/^\s*·\s*/, "")
                                              : `${percent}%`}
                                          </span>
                                        </>
                                      ) : null}
                                    </div>
                                    {!failed && percent !== null ? (
                                      <div className="top-status-track" aria-hidden="true">
                                        <span className="top-status-fill" style={{ width: `${percent}%` }} />
                                      </div>
                                    ) : !failed && showIndeterminate ? (
                                      <div className="top-status-track" aria-hidden="true">
                                        <span className="top-status-fill is-indeterminate" />
                                      </div>
                                    ) : null}
                                  </div>
                                  {actions.length > 0 ? (
                                    <div className="top-status-task-icons">
                                      {actions.map((actionKey) => {
                                        const icon =
                                          actionKey === "pause"
                                            ? pauseIcon
                                            : actionKey === "resume"
                                              ? playIcon
                                              : actionKey === "retry"
                                                ? refreshIcon
                                                : closeIcon;
                                        return (
                                          <button
                                            key={actionKey}
                                            type="button"
                                            className={`top-status-icon-action${actionKey === "cancel" ? " is-danger" : ""}`}
                                            aria-label={t(`topStatus.actions.${actionKey}`)}
                                            data-tip={t(`topStatus.actions.${actionKey}`)}
                                            data-tip-side="top"
                                            disabled={busy !== ""}
                                            onClick={() => void actTask(task, actionKey)}
                                          >
                                            <SvgIcon src={icon} />
                                          </button>
                                        );
                                      })}
                                    </div>
                                  ) : null}
                                </article>
                              );
                            })}
                          </div>
                        ) : null}
                      </section>
                    ) : null}

                    {completedTasks.length > 0 ? (
                      <section className="top-status-group">
                        <div className="top-status-group-head">
                          <button
                            type="button"
                            className="top-status-group-toggle"
                            aria-expanded={!completedCollapsed}
                            onClick={() => setCompletedCollapsed((v) => !v)}
                          >
                            <SvgIcon
                              src={chevronDownIcon}
                              className={`top-status-group-chevron${completedCollapsed ? " is-collapsed" : ""}`}
                            />
                            <span>{t("topStatus.completedGroup")}</span>
                          </button>
                          <button
                            type="button"
                            className="top-status-clear-all"
                            disabled={busy !== ""}
                            onClick={() => void clearAllCompleted()}
                          >
                            {t("topStatus.clearAll")}
                          </button>
                        </div>

                        {!completedCollapsed ? (
                          <div className="top-status-task-rows">
                            {completedTasks.map((task) => {
                              const relTime = formatRelativeTime(task.updatedAt || task.createdAt);
                              const isFailed = isFailedTask(task);
                              const isCancelled = task.status === "cancelled";
                              const targetName = task.instanceId ? instanceName(task.instanceId) : "";
                              const errorTip = task.error
                                ? formatTaskError(task.error.message)
                                : undefined;
                              const subtitle = isFailed
                                ? statusText("failed")
                                : isCancelled
                                  ? statusText("cancelled")
                                  : taskKindLabel(task);
                              return (
                                <article className="top-status-task-row" key={task.id}>
                                  <div
                                    className={`top-status-task-badge${
                                      isFailed ? " is-failed" : isCancelled ? " is-cancelled" : " is-done"
                                    }`}
                                    aria-hidden="true"
                                  >
                                    <SvgIcon src={isInstanceInstallTask(task) ? cubeIcon : downloadIcon} />
                                  </div>
                                  <div
                                    className="top-status-task-main"
                                    data-tip={isFailed ? errorTip : undefined}
                                    data-tip-side="left"
                                  >
                                    <div className={`top-status-task-name${isFailed ? " is-failed" : ""}`}>
                                      {formatTaskDisplayName(task.name)}
                                    </div>
                                    <div className="top-status-task-sub">
                                      {targetName ? (
                                        <>
                                          <TargetArrowIcon />
                                          <span className="top-status-sub-text">{targetName}</span>
                                          {relTime ? (
                                            <>
                                              <span className="top-status-sub-dot" aria-hidden="true" />
                                              <span className="top-status-sub-pct">{relTime}</span>
                                            </>
                                          ) : null}
                                        </>
                                      ) : (
                                        <>
                                          {relTime ? <span>{relTime}</span> : null}
                                          {relTime ? (
                                            <span className="top-status-sub-dot" aria-hidden="true" />
                                          ) : null}
                                          <span className="top-status-sub-text">{subtitle}</span>
                                        </>
                                      )}
                                    </div>
                                  </div>
                                  <div className="top-status-task-icons">
                                    {isFailed && task.allowedActions.includes("retry") ? (
                                      <button
                                        type="button"
                                        className="top-status-icon-action"
                                        aria-label={t("topStatus.actions.retry")}
                                        data-tip={t("topStatus.actions.retry")}
                                        data-tip-side="top"
                                        disabled={busy !== ""}
                                        onClick={() => void actTask(task, "retry")}
                                      >
                                        <SvgIcon src={refreshIcon} />
                                      </button>
                                    ) : null}
                                    <button
                                      type="button"
                                      className="top-status-icon-action is-danger"
                                      aria-label={t("topStatus.actions.delete")}
                                      data-tip={t("topStatus.actions.delete")}
                                      data-tip-side="top"
                                      disabled={busy !== ""}
                                      onClick={() => void removeCompletedTask(task)}
                                    >
                                      <SvgIcon src={trashIcon} />
                                    </button>
                                  </div>
                                </article>
                              );
                            })}
                          </div>
                        ) : null}
                      </section>
                    ) : null}
                  </>
                )}

                {status ? (
                  <p className="top-status-result" role="status">
                    {status}
                  </p>
                ) : null}
              </div>
            </div>
          )}

          {open === "games" && status ? (
            <p className="top-status-result" role="status">
              {status}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
