import { translate } from "../../i18n";
import type { GameSessionInfo, TaskInfo } from "../../types/launcher";

export type LaunchToastOutcome = "active" | "cancelling" | "succeeded" | "failed" | "cancelled";

export interface LaunchPresentation {
  outcome: LaunchToastOutcome;
  detail: string;
  targetProgress: number;
  errorMessage?: string;
}

const PHASE_PROGRESS: Record<string, number> = {
  waiting: 16,
  queued: 16,
  resolvingVersion: 32,
  selectingJava: 50,
  authenticating: 60,
  preparingFiles: 74,
  cancelling: 0,
  cancelled: 0,
  succeeded: 88,
};

function phaseDetail(phase: string): string | undefined {
  if (!(phase in PHASE_PROGRESS)) return undefined;
  return translate(`launchToast.phase.${phase}`);
}

/** 正在推进中的游戏会话状态（准备中、拉起中、停止中）。 */
export function isPendingGameStatus(status: string): boolean {
  return status === "preparing" || status === "starting" || status === "stopping";
}

/** 从 Error、ApiError 或 GameSessionInfo.error 中提取可读错误文案。 */
export function extractErrorMessage(error: unknown): string {
  if (typeof error === "string") return error.trim();
  if (error instanceof Error) return error.message.trim();
  if (error && typeof error === "object" && "message" in error) {
    const message = (error as { message?: unknown }).message;
    if (typeof message === "string") return message.trim();
  }
  return "";
}

/** 把可能带长路径的错误信息整理成适合 LaunchToast 两行显示的摘要。 */
export function summarizeLaunchError(message: string): string {
  const cleaned = message.trim();
  if (!cleaned) return translate("launchToast.errorFallback");
  const withoutLog = cleaned.replace(/[，,]\s*日志[:：].*$/, "").trim();
  return withoutLog.length > 0 ? withoutLog : cleaned;
}

/** 根据后端 task 与 game 会话快照推导主页 LaunchToast 的当前展示状态。 */
export function deriveLaunchPresentation(
  task: TaskInfo | undefined,
  game: GameSessionInfo | undefined,
  cancelRequested: boolean,
  fallbackProgress: number,
): LaunchPresentation {
  const taskError = extractErrorMessage(task?.error);
  const gameError = extractErrorMessage(game?.error);

  if (task?.status === "failed" || game?.status === "failed") {
    const errorMessage = taskError || gameError || translate("launchToast.errorCheckLogs");
    return {
      outcome: "failed",
      detail: summarizeLaunchError(errorMessage),
      targetProgress: Math.max(fallbackProgress, 20),
      errorMessage,
    };
  }

  if (
    task?.status === "cancelled" ||
    (cancelRequested && (game?.status === "exited" || game?.status === "stopped"))
  ) {
    return {
      outcome: "cancelled",
      detail: translate("launchToast.stoppedFlow"),
      targetProgress: fallbackProgress,
    };
  }

  if (game?.status === "exited" || game?.status === "stopped") {
    if (game.exitCode !== null && game.exitCode !== 0) {
      const errorMessage = gameError || translate("launchToast.exitedWithCode", { code: game.exitCode });
      return {
        outcome: "failed",
        detail: summarizeLaunchError(errorMessage),
        targetProgress: Math.max(fallbackProgress, 20),
        errorMessage,
      };
    }
    return {
      outcome: "cancelled",
      detail: translate("launchToast.processExited"),
      targetProgress: fallbackProgress,
    };
  }

  if (game?.status === "running" && (!task || task.status === "succeeded")) {
    return {
      outcome: "succeeded",
      detail: translate("launchToast.windowReady"),
      targetProgress: 100,
    };
  }

  if (cancelRequested || task?.status === "cancelling" || game?.status === "stopping") {
    return {
      outcome: "cancelling",
      detail: translate("launchToast.phase.cancelling"),
      targetProgress: fallbackProgress,
    };
  }

  if (game?.status === "starting") {
    return {
      outcome: "active",
      detail: translate("launchToast.startingWindow"),
      targetProgress: 90,
    };
  }

  const phase = task?.phase ?? "";
  if (task?.progress && task.progress.total !== null && task.progress.total > 0) {
    const ratio = Math.min(1, Math.max(0, task.progress.completed / task.progress.total));
    return {
      outcome: "active",
      detail: phaseDetail(phase) ?? (phase || translate("launchToast.preparingLaunch")),
      targetProgress: Math.round(16 + ratio * 74),
    };
  }

  const mappedDetail = phaseDetail(phase);
  if (mappedDetail !== undefined) {
    return {
      outcome: "active",
      detail: mappedDetail,
      targetProgress: Math.max(fallbackProgress, PHASE_PROGRESS[phase]),
    };
  }

  return {
    outcome: "active",
    detail: phase || translate("launchToast.preparingLaunch"),
    targetProgress: Math.max(fallbackProgress, 22),
  };
}
