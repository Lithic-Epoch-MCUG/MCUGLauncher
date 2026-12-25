import { useDependencyCheck } from "../shell/DependencyCheck";
import { useEffect, useMemo, useRef, useState } from "react";
import checkIcon from "../assets/icons/ui/check.svg";
import chevronDownIcon from "../assets/icons/ui/chevron-down.svg";
import closeIcon from "../assets/icons/ui/close.svg";
import cubeIcon from "../assets/icons/ui/cube.svg";
import playIcon from "../assets/icons/ui/play.svg";
import stopIcon from "../assets/icons/ui/stop.svg";
import SkinAvatar from "../components/SkinAvatar";
import SvgIcon from "../components/SvgIcon";
import { stopGame } from "../api/commands/games";
import { launchGame } from "../api/commands/launch";
import { pickFolder } from "../api/commands/pathPicker";
import { saveSettings } from "../api/commands/settings";
import { selectInstance as selectInstanceCommand } from "../api/commands/state";
import { taskAction } from "../api/commands/tasks";
import { translate, useI18n } from "../i18n";
import { resolveAccountUuid } from "../utils/playerUuid";
import type { GameSessionInfo, InstanceInfo } from "../types/launcher";
import {
  loadGameRootAliases,
  normalizeRootKey,
  orderGameRoots,
  resolveGameRootName,
} from "../shell/gameRootPrefs";
import { setGuideMode, useGuideMode } from "../shell/guideModePreference";
import { useNavigation } from "../shell/navigation";
import { usePresence } from "../shell/usePresence";
import { useToast } from "../shell/toast";
import { useLauncher } from "../state/launcher";
import {
  PluginMountView,
  usePluginExtensions,
  usePluginWidgets,
} from "../state/pluginExtensions";
import LaunchToast from "./home/LaunchToast";
import {
  deriveLaunchPresentation,
  extractErrorMessage,
  isPendingGameStatus,
  type LaunchToastOutcome,
} from "./home/launchFeedback";
import "./HomePage.css";

/** 启动或停止期间的高频轮询间隔（ms） */
const LAUNCH_POLL_MS = 350;

interface TrackedLaunch {
  key: number;
  instanceId: string;
  name: string;
  sessionId: string;
  taskId: string | null;
  outcome: LaunchToastOutcome;
  detail: string;
  targetProgress: number;
  cancelRequested: boolean;
  settled: boolean;
}

function accountKindLabel(kind: string): string {
  if (kind === "microsoft") return translate("home.accountKind.microsoft");
  if (kind === "offline") return translate("home.accountKind.offline");
  if (kind === "mua" || kind === "external") return translate("home.accountKind.external");
  return kind || translate("home.notLoggedIn");
}

/** 启动页：水平与垂直居中的三件套（左：账户头像悬停下拉；中：实例点击下拉；右：启动按钮）。 */
export default function HomePage() {
  const { openAccount, openInstanceManager } = useNavigation();
  const { notify } = useToast();
  const checkDependencies = useDependencyCheck();
  const { t } = useI18n();
  const guideMode = useGuideMode();
  const { emitHook } = usePluginExtensions();
  const homeWidgets = usePluginWidgets("home.widget");
  const {
    overview,
    accounts,
    instances: instanceCatalog,
    settings,
    resourceVersions,
    avatar,
    tasks,
    games,
    refreshState,
    refreshSettingsResources,
    refreshTasks,
    refreshGames,
  } = useLauncher();

  const [submitting, setSubmitting] = useState(false);
  const submittingRef = useRef(false);
  const [switchingInstanceId, setSwitchingInstanceId] = useState("");
  const [switchingRoot, setSwitchingRoot] = useState(false);
  const [tracked, setTracked] = useState<TrackedLaunch | null>(null);
  const [stoppingSessionId, setStoppingSessionId] = useState<string | null>(null);
  const settledLaunchSessionsRef = useRef<Set<string>>(new Set());
  const notifiedCrashSessionsRef = useRef<Set<string>>(new Set());
  const observedRunningRef = useRef<Map<string, string>>(new Map());

  /** 左侧账户头像点击下拉 */
  const [accountOpen, setAccountOpen] = useState(false);
  const accountWrapRef = useRef<HTMLDivElement>(null);
  const accountPop = usePresence(accountOpen, 140);

  /** 中间实例选择点击下拉（左键选实例，右键选游戏目录） */
  const [instanceOpen, setInstanceOpen] = useState(false);
  const [rootMenuOpen, setRootMenuOpen] = useState(false);
  const instanceWrapRef = useRef<HTMLDivElement>(null);
  const instancePop = usePresence(instanceOpen, 140);
  const rootMenuPop = usePresence(rootMenuOpen, 140);

  const activeRoot = settings?.root ?? "";
  const activeRootKey = normalizeRootKey(activeRoot);
  const gameRoots = useMemo(
    () => orderGameRoots([...(settings?.gameRoots ?? []), activeRoot]),
    [settings?.gameRoots, activeRoot],
  );
  const rootAliases = useMemo(() => loadGameRootAliases(), [rootMenuOpen]);

  const instances = (instanceCatalog?.items ?? []).filter(
    (item) => item.name.length > 0 && !item.isPlaceholder,
  );
  const current = overview
    ? instances.find((item) => item.id === overview.selectedInstanceId)
    : undefined;

  const instanceNameOf = (instanceId: string) => {
    const matched = instances.find((item) => item.id === instanceId);
    return matched ? matched.displayName || matched.name : instanceId;
  };

  // 账户下拉、实例下拉与目录右键下拉：点外部或按 Esc 关闭
  useEffect(() => {
    if (!accountOpen && !instanceOpen && !rootMenuOpen) return;
    const onDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (accountOpen && accountWrapRef.current && !accountWrapRef.current.contains(target)) {
        setAccountOpen(false);
      }
      if ((instanceOpen || rootMenuOpen) && instanceWrapRef.current && !instanceWrapRef.current.contains(target)) {
        setInstanceOpen(false);
        setRootMenuOpen(false);
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setAccountOpen(false);
        setInstanceOpen(false);
        setRootMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [accountOpen, instanceOpen, rootMenuOpen]);

  // 切回主页或从其他页面发起启动时，自动接管当前实例仍在进行的启动会话
  useEffect(() => {
    if (tracked || !current) return;
    const activeGame = games.find(
      (game) =>
        game.instanceId === current.id &&
        (game.status === "preparing" || game.status === "starting") &&
        !settledLaunchSessionsRef.current.has(game.sessionId),
    );
    if (!activeGame) return;
    const matchingTask = tasks.find(
      (task) => task.kind === "launch" && task.instanceId === current.id,
    );
    const presentation = deriveLaunchPresentation(matchingTask, activeGame, false, 16);
    if (
      presentation.outcome === "succeeded" ||
      presentation.outcome === "failed" ||
      presentation.outcome === "cancelled"
    ) {
      return;
    }
    setTracked({
      key: Date.now(),
      instanceId: current.id,
      name: current.displayName || current.name,
      sessionId: activeGame.sessionId,
      taskId: matchingTask?.id ?? null,
      outcome: presentation.outcome,
      detail: presentation.detail,
      targetProgress: presentation.targetProgress,
      cancelRequested: false,
      settled: false,
    });
  }, [tracked, current, games, tasks]);

  // 同步正在追踪的启动会话进度与终态
  useEffect(() => {
    if (!tracked || tracked.settled) return;
    const task = tracked.taskId ? tasks.find((item) => item.id === tracked.taskId) : undefined;
    const game = games.find((item) => item.sessionId === tracked.sessionId);
    if (!task && !game) return;

    const next = deriveLaunchPresentation(
      task,
      game,
      tracked.cancelRequested,
      tracked.targetProgress,
    );
    const terminal =
      next.outcome === "succeeded" ||
      next.outcome === "failed" ||
      next.outcome === "cancelled";

    if (terminal) {
      if (!settledLaunchSessionsRef.current.has(tracked.sessionId)) {
        settledLaunchSessionsRef.current.add(tracked.sessionId);
        if (next.outcome === "succeeded") {
          notify(t("home.launchedNotify", { name: tracked.name }));
        } else if (next.outcome === "failed") {
          notifiedCrashSessionsRef.current.add(tracked.sessionId);
          notify(next.errorMessage || t("home.launchFailedNotify"));
        } else {
          notify(t("home.launchCancelledNotify"));
        }
      }
      setTracked((previous) =>
        previous && previous.sessionId === tracked.sessionId
          ? {
              ...previous,
              outcome: next.outcome,
              detail: next.detail,
              targetProgress: next.targetProgress,
              settled: true,
            }
          : previous,
      );
      return;
    }

    if (
      next.outcome !== tracked.outcome ||
      next.detail !== tracked.detail ||
      next.targetProgress !== tracked.targetProgress
    ) {
      setTracked((previous) =>
        previous && previous.sessionId === tracked.sessionId
          ? {
              ...previous,
              outcome: next.outcome,
              detail: next.detail,
              targetProgress: next.targetProgress,
            }
          : previous,
      );
    }
  }, [tracked, tasks, games, notify]);

  // 监测运行中游戏的关闭完成与运行期异常崩溃
  useEffect(() => {
    for (const game of games) {
      const name = instanceNameOf(game.instanceId);
      if (game.status === "running" || game.status === "stopping") {
        observedRunningRef.current.set(game.sessionId, name);
        continue;
      }

      if (
        stoppingSessionId === game.sessionId &&
        (game.status === "exited" || game.status === "stopped" || game.status === "failed")
      ) {
        setStoppingSessionId(null);
        observedRunningRef.current.delete(game.sessionId);
        if (game.status === "failed") {
          notify(extractErrorMessage(game.error) || t("home.crashedNotify", { name }));
        } else {
          notify(t("home.stoppedNotify", { name }));
        }
        continue;
      }

      if (game.status === "failed" && observedRunningRef.current.has(game.sessionId)) {
        const runningName = observedRunningRef.current.get(game.sessionId) ?? name;
        observedRunningRef.current.delete(game.sessionId);
        if (tracked?.sessionId !== game.sessionId && !notifiedCrashSessionsRef.current.has(game.sessionId)) {
          notifiedCrashSessionsRef.current.add(game.sessionId);
          notify(extractErrorMessage(game.error) || t("home.crashedNotify", { name: runningName }));
        }
      } else if (game.status === "exited" || game.status === "stopped") {
        observedRunningRef.current.delete(game.sessionId);
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [games, stoppingSessionId, tracked?.sessionId, notify]);

  // 启动或关闭过渡阶段启用高频轮询
  const hasPendingForCurrent = Boolean(
    current && games.some((game) => game.instanceId === current.id && isPendingGameStatus(game.status)),
  );
  const needsFastPoll = Boolean(
    (tracked && !tracked.settled) || stoppingSessionId !== null || hasPendingForCurrent,
  );

  useEffect(() => {
    if (!needsFastPoll) return;
    let inFlight = false;
    const poll = async () => {
      if (inFlight) return;
      inFlight = true;
      try {
        await Promise.allSettled([refreshTasks(), refreshGames()]);
      } finally {
        inFlight = false;
      }
    };
    const timer = window.setInterval(() => void poll(), LAUNCH_POLL_MS);
    return () => window.clearInterval(timer);
  }, [needsFastPoll, refreshTasks, refreshGames]);

  if (!overview || !accounts || !instanceCatalog) {
    return (
      <div className="home">
        <div className="muted">{t("home.loadingState")}</div>
      </div>
    );
  }

  const activeAccount = accounts.find((account) => account.id === overview.activeAccountId) ?? accounts[0];
  const playerName = activeAccount?.player?.trim() || t("home.notLoggedIn");
  const playerKind = activeAccount ? accountKindLabel(activeAccount.kind) : t("home.addOrSignInHint");
  const activeSkinImage = avatar && !avatar.fallback ? avatar.image : "";

  const runningGame = current
    ? games.find((game) => game.instanceId === current.id && game.status === "running")
    : undefined;
  const stoppingGame = current
    ? games.find((game) => game.instanceId === current.id && game.status === "stopping")
    : undefined;

  const isLaunching = Boolean(
    tracked && (tracked.outcome === "active" || tracked.outcome === "cancelling"),
  );
  const isCancelling = tracked?.outcome === "cancelling";
  const isStopping = Boolean(
    stoppingGame || (runningGame && stoppingSessionId === runningGame.sessionId),
  );
  const isRunning = Boolean(runningGame && !isLaunching && !isStopping);

  const chooseInstance = async (item: InstanceInfo) => {
    if (switchingInstanceId) return;
    if (item.id === current?.id) {
      setInstanceOpen(false);
      return;
    }
    setSwitchingInstanceId(item.id);
    try {
      await selectInstanceCommand(item.id);
      await refreshState();
      setInstanceOpen(false);
    } catch (error) {
      notify(extractErrorMessage(error) || t("home.switchInstanceFailed"));
    } finally {
      setSwitchingInstanceId("");
    }
  };

  const launch = async () => {
    if (submittingRef.current || isLaunching || isStopping) return;
    if (!current) {
      notify(t("home.selectInstanceFirst"));
      return;
    }
    submittingRef.current = true;
    setSubmitting(true);
    const launchAccountId = overview.activeAccountId ?? "";
    try {
      if (!await checkDependencies(current.id, current.displayName || current.name)) return;
      emitHook("launch:before", { instanceId: current.id, accountId: launchAccountId });
      const result = await launchGame(current.id, launchAccountId);
      emitHook("launch:after", { instanceId: current.id, accountId: launchAccountId, ok: true });
      const displayName = current.displayName || current.name;
      settledLaunchSessionsRef.current.delete(result.sessionId);
      notifiedCrashSessionsRef.current.delete(result.sessionId);
      setTracked({
        key: Date.now(),
        instanceId: current.id,
        name: displayName,
        sessionId: result.sessionId,
        taskId: result.taskId,
        outcome: "active",
        detail: t("home.waitingLaunch"),
        targetProgress: 16,
        cancelRequested: false,
        settled: false,
      });
      void Promise.allSettled([refreshTasks(), refreshGames()]);
    } catch (error) {
      emitHook("launch:after", { instanceId: current.id, accountId: launchAccountId, ok: false });
      notify(extractErrorMessage(error) || t("home.launchFailedGeneric"));
    } finally {
      submittingRef.current = false;
      setSubmitting(false);
    }
  };

  const cancelLaunch = async () => {
    if (!tracked || tracked.outcome !== "active" || tracked.cancelRequested) return;
    const { taskId, sessionId } = tracked;
    setTracked((previous) =>
      previous && previous.sessionId === sessionId
        ? {
            ...previous,
            cancelRequested: true,
            outcome: "cancelling",
            detail: t("home.cancellingLaunch"),
          }
        : previous,
    );

    const task = taskId ? tasks.find((item) => item.id === taskId) : undefined;
    let cancelFailed: unknown = null;

    if (taskId && (!task || task.status === "queued" || task.status === "running")) {
      try {
        await taskAction(taskId, "cancel");
        void Promise.allSettled([refreshTasks(), refreshGames()]);
        return;
      } catch (error) {
        cancelFailed = error;
      }
    }

    try {
      await stopGame(sessionId);
    } catch (error) {
      if (cancelFailed && !games.some((item) => item.sessionId === sessionId)) {
        notify(extractErrorMessage(error) || extractErrorMessage(cancelFailed) || t("home.cancelLaunchFailed"));
      }
    }
    void Promise.allSettled([refreshTasks(), refreshGames()]);
  };

  const stopCurrentGame = async (game: GameSessionInfo) => {
    if (stoppingSessionId) return;
    const name = instanceNameOf(game.instanceId);
    setStoppingSessionId(game.sessionId);
    try {
      await stopGame(game.sessionId);
      notify(t("home.stoppingNotify", { name }));
      void refreshGames();
    } catch (error) {
      setStoppingSessionId(null);
      notify(extractErrorMessage(error) || t("home.stopGameFailed"));
    }
  };

  const chooseGameRoot = async (path: string) => {
    if (switchingRoot) return;
    if (normalizeRootKey(path) === activeRootKey) {
      setRootMenuOpen(false);
      return;
    }
    setSwitchingRoot(true);
    try {
      const result = await saveSettings({ root: path }, resourceVersions.settings?.revision ?? 0);
      await refreshSettingsResources(result.changed);
      setRootMenuOpen(false);
      notify(t("home.switchedRootNotify", { name: resolveGameRootName(path, rootAliases) }));
    } catch (error) {
      notify(extractErrorMessage(error) || t("home.switchRootFailed"));
    } finally {
      setSwitchingRoot(false);
    }
  };

  const addGameRootFromHome = async () => {
    if (switchingRoot) return;
    try {
      const picked = await pickFolder({ title: t("home.pickRootTitle") });
      if (picked) await chooseGameRoot(picked);
    } catch (error) {
      notify(extractErrorMessage(error) || t("home.pickRootFailed"));
    }
  };

  const handleLaunchClick = () => {
    if (isLaunching) {
      void cancelLaunch();
    } else if (isRunning && runningGame) {
      void stopCurrentGame(runningGame);
    } else {
      void launch();
    }
  };

  return (
    <div className="home">
      <div className="home-center-dock">
        {tracked ? (
          <div className="home-toast-slot">
            <LaunchToast
              key={tracked.key}
              name={tracked.name}
              outcome={tracked.outcome}
              detail={tracked.detail}
              targetProgress={tracked.targetProgress}
              onExit={() => setTracked((currentTracked) => (currentTracked?.key === tracked.key ? null : currentTracked))}
            />
          </div>
        ) : null}

        <div className="home-launch-bar">
          {/* 左：账户头像，左键下拉出账户信息与切换按钮，右键直达账户页 */}
          <div className="home-account-wrap" ref={accountWrapRef}>
            <button
              type="button"
              className={`home-avatar-btn${accountOpen ? " is-open" : ""}`}
              aria-label={t("home.currentAccountAria", { name: playerName })}
              aria-expanded={accountOpen}
              data-guide-tip="lmb+user|rmb+goto"
              data-tip-side="top"
              onClick={() => {
                setInstanceOpen(false);
                setRootMenuOpen(false);
                setAccountOpen((open) => !open);
              }}
              onContextMenu={(event) => {
                event.preventDefault();
                setAccountOpen(false);
                setInstanceOpen(false);
                setRootMenuOpen(false);
                openAccount();
              }}
            >
              <SkinAvatar
                skin={activeSkinImage}
                fallback={avatar?.fallback}
                seed={activeAccount ? (resolveAccountUuid(activeAccount) ?? activeAccount.player) : playerName}
                className="home-avatar-img"
              />
            </button>

            {accountPop.mounted ? (
              <div className={`home-dropdown home-account-pop${accountPop.closing ? " is-closing" : ""}`}>
                <div className="home-account-info">
                  <SkinAvatar
                    skin={activeSkinImage}
                    fallback={avatar?.fallback}
                    seed={activeAccount ? (resolveAccountUuid(activeAccount) ?? activeAccount.player) : playerName}
                    className="home-account-avatar"
                  />
                  <div className="home-account-meta">
                    <span className="home-account-name">{playerName}</span>
                    <span className="home-account-kind">{playerKind}</span>
                  </div>
                </div>
                <button
                  type="button"
                  className="btn soft home-account-switch"
                  onClick={() => {
                    setAccountOpen(false);
                    openAccount();
                  }}
                >
                  {t("home.switchAccount")}
                </button>
              </div>
            ) : null}
          </div>

          {/* 中：实例选择，左键下拉出简要实例选择栏，右键下拉出游戏目录选择栏 */}
          <div className="home-instance-wrap" ref={instanceWrapRef}>
            <button
              type="button"
              className={`home-instance-btn${instanceOpen || rootMenuOpen ? " is-open" : ""}`}
              aria-expanded={instanceOpen || rootMenuOpen}
              aria-haspopup="listbox"
              data-guide-tip="lmb+cube|rmb+folder"
              data-tip-side="top"
              onClick={() => {
                setAccountOpen(false);
                setRootMenuOpen(false);
                setInstanceOpen((open) => !open);
              }}
              onContextMenu={(event) => {
                event.preventDefault();
                setAccountOpen(false);
                setInstanceOpen(false);
                setRootMenuOpen((open) => !open);
              }}
            >
              <SvgIcon src={cubeIcon} className="home-instance-icon" />
              <span className="home-instance-text">
                <span className="home-instance-name">
                  {current ? current.displayName || current.name : t("home.selectInstance")}
                </span>
                {current ? (
                  <span className="home-instance-sub">
                    {current.minecraft} · {current.loader}
                  </span>
                ) : null}
              </span>
              <SvgIcon
                src={chevronDownIcon}
                className={`home-instance-caret${instanceOpen || rootMenuOpen ? " is-open" : ""}`}
              />
            </button>

            {rootMenuPop.mounted ? (
              <div
                role="listbox"
                aria-label={t("home.selectGameRoot")}
                className={`home-dropdown home-instance-pop${rootMenuPop.closing ? " is-closing" : ""}`}
              >
                <div className="home-dropdown-head">{t("home.selectGameRoot")}</div>
                <div className="home-instance-list">
                  {gameRoots.length === 0 ? (
                    <div className="home-instance-empty">{t("home.noGameRoots")}</div>
                  ) : (
                    gameRoots.map((path) => {
                      const selected = normalizeRootKey(path) === activeRootKey;
                      const label = resolveGameRootName(path, rootAliases);
                      return (
                        <button
                          key={path}
                          type="button"
                          role="option"
                          aria-selected={selected}
                          disabled={switchingRoot}
                          className={`home-instance-option${selected ? " is-selected" : ""}`}
                          onClick={() => void chooseGameRoot(path)}
                        >
                          <span className="home-instance-opt-text">
                            <span className="home-instance-opt-name">{label}</span>
                            <span className="home-instance-opt-sub">{path}</span>
                          </span>
                          {selected ? <SvgIcon src={checkIcon} className="home-instance-check" /> : null}
                        </button>
                      );
                    })
                  )}
                </div>
                <div className="home-instance-foot">
                  <button
                    type="button"
                    className="btn ghost home-instance-manage"
                    disabled={switchingRoot || !settings}
                    onClick={() => void addGameRootFromHome()}
                  >
                    {t("home.addGameRoot")}
                  </button>
                </div>
              </div>
            ) : null}

            {instancePop.mounted ? (
              <div
                role="listbox"
                className={`home-dropdown home-instance-pop${instancePop.closing ? " is-closing" : ""}`}
              >
                <div className="home-instance-list">
                  {instances.length === 0 ? (
                    <div className="home-instance-empty">{t("home.noInstancesInRoot")}</div>
                  ) : (
                    instances.map((item) => {
                      const selected = item.id === current?.id;
                      return (
                        <button
                          key={item.id}
                          type="button"
                          role="option"
                          aria-selected={selected}
                          disabled={switchingInstanceId.length > 0}
                          className={`home-instance-option${selected ? " is-selected" : ""}`}
                          onClick={() => void chooseInstance(item)}
                        >
                          <span className="home-instance-opt-text">
                            <span className="home-instance-opt-name">{item.displayName || item.name}</span>
                            <span className="home-instance-opt-sub">
                              {item.minecraft} · {item.loader}
                            </span>
                          </span>
                          {selected ? <SvgIcon src={checkIcon} className="home-instance-check" /> : null}
                        </button>
                      );
                    })
                  )}
                </div>
                <div className="home-instance-foot">
                  <button
                    type="button"
                    className="btn ghost home-instance-manage"
                    onClick={() => {
                      setInstanceOpen(false);
                      openInstanceManager(current?.id);
                    }}
                  >
                    {t("home.manageInstancesAndRoots")}
                  </button>
                </div>
              </div>
            ) : null}

            {guideMode ? (
              <button
                type="button"
                className={`btn ghost home-guide-dismiss${instanceOpen || rootMenuOpen ? " is-hidden" : ""}`}
                onClick={() => {
                  setGuideMode(false);
                  notify(t("home.guideModeDismissed"));
                }}
              >
                <SvgIcon src={closeIcon} className="home-guide-dismiss-icon" />
                <span>{t("home.dismissGuideMode")}</span>
              </button>
            ) : null}
          </div>

          {/* 右：启动按钮 */}
          <button
            type="button"
            className={`btn primary home-play-btn${isLaunching ? " is-launching" : ""}${isRunning || isStopping ? " is-running" : ""}`}
            disabled={submitting || isCancelling || isStopping}
            data-guide-tip={isRunning ? "lmb+stop" : "lmb+play"}
            data-tip-side="top"
            onClick={handleLaunchClick}
          >
            <SvgIcon
              src={isLaunching ? closeIcon : isRunning || isStopping ? stopIcon : playIcon}
              className="home-play-icon"
            />
            <span>
              {isCancelling
                ? t("home.cancelling")
                : isLaunching
                  ? t("home.cancelLaunch")
                  : isStopping
                    ? t("home.stopping")
                    : isRunning
                      ? t("home.stopGame")
                      : t("home.launchGame")}
            </span>
          </button>
        </div>

        {homeWidgets.length > 0 ? (
          <div className="home-plugin-widgets">
            {homeWidgets.map((widget) => (
              <div key={widget.fullKey} className="card home-plugin-widget-card">
                <PluginMountView mount={widget.mount} pluginName={widget.pluginName} />
              </div>
            ))}
          </div>
        ) : null}
      </div>
    </div>
  );
}
