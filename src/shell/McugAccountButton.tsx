import { useEffect, useRef, useState } from "react";
import {
  cancelMcugLogin,
  exchangeMcugCode,
  logoutMcugAccount,
  startMcugLogin,
  type McugAccountInfo,
} from "../api/commands/mcugAuth";
import { openExternalUrl } from "../api/shellBridge";
import appLogoMark from "../assets/icons/app-logo-mark.svg";
import navAccount from "../assets/icons/nav/nav-account.svg";
import editIcon from "../assets/icons/ui/edit.svg";
import jumpIcon from "../assets/icons/ui/jump.svg";
import plusIcon from "../assets/icons/ui/plus.svg";
import { AppInput } from "../components/AppInput";
import Modal from "../components/Modal";
import SvgIcon from "../components/SvgIcon";
import { useI18n } from "../i18n";
import { useNavigation } from "./navigation";
import { useMcugAccount } from "../state/mcugAccount";
import { useToast } from "./toast";
import "./McugAccountButton.css";

function userInitial(user: McugAccountInfo): string {
  const source = (user.nickname || user.mcUsername || user.email || "M").trim();
  return source.slice(0, 1).toUpperCase();
}

/**
 * 左侧导航栏底部的 MCUG 社团账号入口（对齐 Modrinth App 交互）：
 * - 未登录：点击弹出登录窗口（浏览器一键授权 + 手动粘贴授权码）；
 * - 已登录：点击在头像右侧弹出气泡菜单（查看个人主页 / 添加好友 / 账户设置 / 官网中心 / 退出登录）。
 */
export default function McugAccountButton() {
  const { t } = useI18n();
  const { notify } = useToast();
  const { openMcugProfile, openMcugAccountSettings, openDiscoverFriends } = useNavigation();
  const {
    user,
    activeGame,
    modalOpen,
    openAccountModal,
    closeAccountModal,
    setUser,
    refreshFriends,
  } = useMcugAccount();

  const [avatarBroken, setAvatarBroken] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [loggingIn, setLoggingIn] = useState(false);
  const [submittingCode, setSubmittingCode] = useState(false);
  const [loggingOut, setLoggingOut] = useState(false);
  const [manualCode, setManualCode] = useState("");
  const [errorMsg, setErrorMsg] = useState("");

  const wrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    setAvatarBroken(false);
  }, [user?.avatarUrl]);

  useEffect(() => {
    if (!menuOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(event.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenuOpen(false);
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [menuOpen]);

  const closeLoginModal = () => {
    if (loggingIn) {
      void cancelMcugLogin().catch(() => undefined);
      setLoggingIn(false);
    }
    setErrorMsg("");
    closeAccountModal();
  };

  const handleBrowserLogin = async () => {
    if (loggingIn || submittingCode) return;
    setErrorMsg("");
    setLoggingIn(true);
    try {
      const account = await startMcugLogin();
      setAvatarBroken(false);
      setUser(account);
      setManualCode("");
      closeAccountModal();
      void refreshFriends(true);
      notify(t("mcugAuth.loginSuccess", { name: account.nickname }));
    } catch (error) {
      const msg = error instanceof Error ? error.message : String(error);
      if (!msg.includes("已取消")) {
        setErrorMsg(msg);
      }
    } finally {
      setLoggingIn(false);
    }
  };

  const handleCancelBrowserLogin = async () => {
    await cancelMcugLogin().catch(() => undefined);
    setLoggingIn(false);
  };

  const handleExchangeCode = async () => {
    const trimmed = manualCode.trim();
    if (!trimmed || submittingCode) return;
    setErrorMsg("");
    setSubmittingCode(true);
    setLoggingIn(false);
    try {
      const account = await exchangeMcugCode(trimmed);
      setAvatarBroken(false);
      setUser(account);
      setManualCode("");
      closeAccountModal();
      void refreshFriends(true);
      notify(t("mcugAuth.loginSuccess", { name: account.nickname }));
    } catch (error) {
      setErrorMsg(error instanceof Error ? error.message : String(error));
    } finally {
      setSubmittingCode(false);
    }
  };

  const handleLogout = async () => {
    if (loggingOut) return;
    setLoggingOut(true);
    setMenuOpen(false);
    try {
      await logoutMcugAccount();
      setUser(null);
      notify(t("mcugAuth.loggedOut"));
    } finally {
      setLoggingOut(false);
    }
  };

  const tipText = user
    ? t("mcugAuth.railTipLoggedIn", { name: user.nickname })
    : t("mcugAuth.railTipLoggedOut");

  const showAvatarImg = Boolean(user?.avatarUrl && !avatarBroken);

  return (
    <>
      <div className="shell-rail-footer" ref={wrapRef}>
        <button
          type="button"
          className={`mcug-rail-btn${user ? " is-logged-in" : ""}${menuOpen ? " is-open" : ""}`}
          aria-label={tipText}
          aria-expanded={user ? menuOpen : undefined}
          data-tip={menuOpen ? undefined : tipText}
          data-tip-side="right"
          data-tip-variant="light"
          onClick={() => {
            if (user) {
              setMenuOpen((prev) => !prev);
            } else {
              setErrorMsg("");
              openAccountModal();
            }
          }}
        >
          {user ? (
            showAvatarImg ? (
              <img
                src={user.avatarUrl}
                alt={user.nickname}
                className="mcug-rail-avatar"
                draggable={false}
                onError={() => setAvatarBroken(true)}
              />
            ) : (
              <span className="mcug-rail-initial">{userInitial(user)}</span>
            )
          ) : (
            <SvgIcon src={navAccount} className="mcug-rail-icon" />
          )}
          {user ? (
            <span
              className={`mcug-rail-dot${activeGame ? " is-playing" : ""}`}
              aria-hidden="true"
            />
          ) : null}
        </button>

        {user && menuOpen ? (
          <div className="mcug-rail-popover" role="menu">
            <button
              type="button"
              role="menuitem"
              className="mcug-pop-item"
              onClick={() => {
                setMenuOpen(false);
                openMcugProfile();
              }}
            >
              <SvgIcon src={navAccount} className="mcug-pop-icon" />
              <span>{t("mcugAuth.menuViewProfile")}</span>
            </button>

            <button
              type="button"
              role="menuitem"
              className="mcug-pop-item"
              onClick={() => {
                setMenuOpen(false);
                openDiscoverFriends();
              }}
            >
              <SvgIcon src={plusIcon} className="mcug-pop-icon" />
              <span>{t("mcugAuth.menuAddFriend")}</span>
            </button>

            <button
              type="button"
              role="menuitem"
              className="mcug-pop-item"
              onClick={() => {
                setMenuOpen(false);
                openMcugAccountSettings();
              }}
            >
              <SvgIcon src={editIcon} className="mcug-pop-icon" />
              <span>{t("mcugAuth.menuAccountSettings")}</span>
            </button>

            <div className="mcug-pop-divider" role="separator" />

            <button
              type="button"
              role="menuitem"
              className="mcug-pop-item"
              onClick={() => {
                setMenuOpen(false);
                void openExternalUrl("https://www.mcug.cn/user");
              }}
            >
              <SvgIcon src={jumpIcon} className="mcug-pop-icon" />
              <span>{t("mcugAuth.openPortal")}</span>
            </button>

            <button
              type="button"
              role="menuitem"
              className="mcug-pop-item is-danger"
              disabled={loggingOut}
              onClick={() => void handleLogout()}
            >
              <svg
                className="mcug-pop-icon"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
                aria-hidden="true"
              >
                <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" />
                <polyline points="16 17 21 12 16 7" />
                <line x1="21" y1="12" x2="9" y2="12" />
              </svg>
              <span>{loggingOut ? t("mcugAuth.loggingOut") : t("mcugAuth.logout")}</span>
            </button>
          </div>
        ) : null}
      </div>

      {modalOpen && !user ? (
        <Modal
          title={t("mcugAuth.loginTitle")}
          width={440}
          dismissOnOverlay={!loggingIn && !submittingCode}
          onClose={closeLoginModal}
          footer={(close) => (
            <button type="button" className="btn ghost" onClick={() => close()}>
              {t("common.cancel")}
            </button>
          )}
        >
          <div className="mcug-login-hero">
            <div className="mcug-login-logo">
              <img src={appLogoMark} alt="" draggable={false} />
            </div>
            <p className="mcug-login-desc">{t("mcugAuth.loginDesc")}</p>
          </div>

          {loggingIn ? (
            <div className="mcug-waiting-box">
              <div className="mcug-waiting-head">
                <span className="mcug-spinner" aria-hidden="true" />
                <span>{t("mcugAuth.waitingBrowser")}</span>
              </div>
              <p className="mcug-waiting-sub">{t("mcugAuth.waitingBrowserHint")}</p>
              <div className="mcug-waiting-actions">
                <button
                  type="button"
                  className="btn ghost"
                  onClick={() => void handleCancelBrowserLogin()}
                >
                  {t("mcugAuth.cancelWaiting")}
                </button>
              </div>
            </div>
          ) : (
            <button
              type="button"
              className="btn primary mcug-browser-btn"
              disabled={submittingCode}
              onClick={() => void handleBrowserLogin()}
            >
              {t("mcugAuth.browserLoginBtn")}
              <SvgIcon src={jumpIcon} className="mcug-inline-icon" />
            </button>
          )}

          <div className="mcug-manual-box">
            <span className="mcug-manual-label">{t("mcugAuth.manualCodeLabel")}</span>
            <div className="mcug-manual-row">
              <AppInput
                value={manualCode}
                placeholder={t("mcugAuth.manualCodePlaceholder")}
                onChange={(event) => setManualCode(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") void handleExchangeCode();
                }}
              />
              <button
                type="button"
                className="btn ghost"
                disabled={submittingCode || manualCode.trim().length === 0}
                onClick={() => void handleExchangeCode()}
              >
                {submittingCode ? t("common.loading") : t("mcugAuth.submitCodeBtn")}
              </button>
            </div>
          </div>

          {errorMsg ? <p className="mcug-error-text">{errorMsg}</p> : null}
        </Modal>
      ) : null}
    </>
  );
}
