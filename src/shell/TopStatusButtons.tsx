import { useCallback, useEffect, useRef, useState } from "react";
import downloadIcon from "../assets/icons/ui/download.svg";
import SvgIcon from "../components/SvgIcon";
import { stopGame } from "../api/commands/games";
import { taskAction } from "../api/commands/tasks";
import { useLauncher } from "../state/launcher";
import type { GameSessionInfo, TaskInfo } from "@mcugl/plugin-sdk/generated";
import "./TopStatusButtons.css";

type StatusKey = "games" | "tasks";

/** 与 TopStatusButtons.css 的淡出时长保持一致。 */
const EXIT_MS = 140;

/** 这些状态的任务已经结束，不再计入活动下载任务。 */
const TERMINAL_TASKS = new Set(["succeeded", "failed", "cancelled"]);

const TASK_ACTIONS: { key: string; label: string }[] = [
  { key: "pause", label: "暂停" },
  { key: "resume", label: "继续" },
  { key: "retry", label: "重试" },
  { key: "cancel", label: "取消" },
  { key: "delete", label: "删除" },
];

const TASK_STATUS: Record<string, string> = {
  queued: "排队中",
  running: "进行中",
  paused: "已暂停",
  cancelling: "正在取消",
  succeeded: "已完成",
  failed: "失败",
  cancelled: "已取消",
};

const TASK_PHASE: Record<string, string> = {
  waiting: "等待开始",
  queued: "排队中",
  running: "进行中",
  paused: "已暂停",
  manifest: "正在获取版本清单",
  metadata: "正在读取版本信息",
  assetIndex: "正在获取资源索引",
  downloading: "正在下载文件",
  installerDownload: "正在下载安装器",
  preparingBase: "正在准备基础版本",
  runningInstaller: "正在运行加载器安装程序",
  publishingLibraries: "正在写入依赖库",
  loaderProfile: "正在获取加载器配置",
  readingPack: "正在解析整合包",
  downloadingPack: "正在下载整合包文件",
  extractingPack: "正在解压整合包",
  verifying: "正在校验文件",
  committing: "正在写入并收尾",
  restoring: "正在读取下载记录",
  recoveryFailed: "恢复失败，可重试",
  succeeded: "已完成",
  failed: "已失败",
  cancelled: "已取消",
};

function statusText(value: string): string {
  return TASK_STATUS[value] ?? value;
}

function phaseText(phase: string): string {
  return TASK_PHASE[phase] ?? phase;
}

function formatTaskError(message: string): string {
  const reqwestMatch = message.match(/error sending request for url \(([^)]+)\)/i);
  if (reqwestMatch) {
    try {
      const host = new URL(reqwestMatch[1]).host;
      return `无法连接到 ${host}，请检查网络或代理设置后重试。`;
    } catch {
      return `网络请求失败，请检查网络或代理设置后重试。（${reqwestMatch[1]}）`;
    }
  }
  if (/timed out|timeout/i.test(message)) {
    return "网络请求超时，请检查网络或代理设置后重试。";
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

  const title = open === "games" ? "正在运行的实例" : "下载任务";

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
      ? "没有运行中的实例"
      : runningGames.length === 1
        ? instanceName(runningGames[0].instanceId)
        : `正在运行 ${runningGames.length} 个实例`;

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
          data-tip={activeTasks.length > 0 ? `下载任务（${activeTasks.length}）` : "下载任务"}
          data-tip-side="bottom"
          aria-label="下载任务"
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
          aria-label="正在运行的实例"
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
              <p className="top-status-empty">当前没有正在运行的实例。</p>
            ) : (
              <div className="top-status-list">
                {runningGames.map((game) => (
                  <article className="top-status-item" key={game.sessionId}>
                    <div className="top-status-item-head">
                      <span className="top-status-item-name">{instanceName(game.instanceId)}</span>
                      <span className="top-status-pill">运行中</span>
                    </div>
                    <span className="top-status-meta">
                      {game.pid === null ? "PID 未知" : `PID ${game.pid}`}
                    </span>
                    <div className="top-status-actions">
                      <button
                        type="button"
                        className="top-status-action"
                        disabled={busy !== ""}
                        onClick={() => void closeGame(game)}
                      >
                        关闭游戏
                      </button>
                    </div>
                  </article>
                ))}
              </div>
            )
          ) : activeTasks.length === 0 ? (
            <p className="top-status-empty">当前没有排队或运行中的任务。</p>
          ) : (
            <div className="top-status-list">
              {activeTasks.map((task) => {
                const percent = taskPercent(task);
                const isActive =
                  task.status === "running" || task.status === "queued" || task.phase === "restoring";
                const showIndeterminate = isActive && percent === null;
                const actions = TASK_ACTIONS.filter((action) =>
                  task.allowedActions.includes(action.key),
                );
                return (
                  <article className="top-status-item" key={task.id}>
                    <div className="top-status-item-head">
                      <span className="top-status-item-name">{task.name}</span>
                      <span className="top-status-pill">
                        {task.phase === "restoring" ? "正在恢复" : statusText(task.status)}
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
                          ? " · 正在校验收尾…"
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
                        {actions.map((action) => (
                          <button
                            key={action.key}
                            type="button"
                            className="top-status-action"
                            disabled={busy !== ""}
                            onClick={() => void actTask(task, action.key)}
                          >
                            {action.label}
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
