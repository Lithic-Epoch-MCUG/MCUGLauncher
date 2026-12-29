import { useEffect, useRef, useState, type ChangeEvent } from "react";
import {
  logoutMcugAccount,
  updateMcugProfile,
  uploadMcugAvatar,
} from "../../api/commands/mcugAuth";
import { openExternalUrl } from "../../api/shellBridge";
import navAccount from "../../assets/icons/nav/nav-account.svg";
import jumpIcon from "../../assets/icons/ui/jump.svg";
import refreshIcon from "../../assets/icons/ui/refresh.svg";
import { AppInput } from "../../components/AppInput";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import { useToast } from "../../shell/toast";
import { useMcugAccount } from "../../state/mcugAccount";
import { cropAndCompressAvatar } from "../../utils/avatarCrop";
import "./McugAccountSettings.css";

const BIO_MAX_LEN = 160;

function initialChar(name: string): string {
  return (name.trim() || "M").slice(0, 1).toUpperCase();
}

/** 设置页「社团账号」分区：参照 Modrinth 个人资料设置排布头像、用户名/绑定信息与简介。 */
export default function McugAccountSettings({ active }: { active: boolean }) {
  const { t } = useI18n();
  const { notify } = useToast();
  const {
    user,
    openAccountModal,
    setUser,
    refreshAccount,
    clearOnUnauthorized,
  } = useMcugAccount();

  const [avatarBroken, setAvatarBroken] = useState(false);
  const [nickname, setNickname] = useState("");
  const [mcUsername, setMcUsername] = useState("");
  const [qqNumber, setQqNumber] = useState("");
  const [bio, setBio] = useState("");
  const [uploadingAvatar, setUploadingAvatar] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [loggingOut, setLoggingOut] = useState(false);
  const [errorMsg, setErrorMsg] = useState("");

  const fileInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    setAvatarBroken(false);
  }, [user?.avatarUrl]);

  useEffect(() => {
    if (!user) return;
    setNickname(user.nickname);
    setMcUsername(user.mcUsername);
    setQqNumber(user.qqNumber);
    setBio(user.bio);
  }, [user?.id, user?.nickname, user?.mcUsername, user?.qqNumber, user?.bio]);

  if (!active) return null;

  if (!user) {
    return (
      <div className="settings-cards">
        <section className="settings-section">
          <h2 className="h2 settings-section-title">{t("settings.sections.mcugAccount")}</h2>
          <div className="card mcug-set-logged-out">
            <div className="mcug-set-empty-icon" aria-hidden="true">
              <SvgIcon src={navAccount} />
            </div>
            <div className="mcug-set-empty-copy">
              <h3 className="mcug-set-heading">{t("mcugAuth.loginTitle")}</h3>
              <p className="muted">{t("mcugAuth.loginDesc")}</p>
            </div>
            <button type="button" className="btn primary" onClick={openAccountModal}>
              {t("mcugAuth.browserLoginBtn")}
            </button>
          </div>
        </section>
      </div>
    );
  }

  const dirty =
    nickname.trim() !== user.nickname ||
    mcUsername.trim() !== user.mcUsername ||
    qqNumber.trim() !== user.qqNumber ||
    bio.trim() !== user.bio;

  const handleAvatarSelected = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file || uploadingAvatar) return;
    setUploadingAvatar(true);
    setErrorMsg("");
    try {
      const dataUrl = await cropAndCompressAvatar(file);
      const updated = await uploadMcugAvatar(dataUrl);
      setAvatarBroken(false);
      setUser(updated);
      notify(t("mcugAuth.avatarUpdated"));
    } catch (error) {
      const code = (error as { code?: string } | null)?.code;
      if (code === "AUTH_REQUIRED") {
        clearOnUnauthorized();
        notify(t("mcugAuth.sessionExpired"));
      } else {
        setErrorMsg(error instanceof Error ? error.message : String(error));
      }
    } finally {
      setUploadingAvatar(false);
    }
  };

  const handleRefresh = async () => {
    if (refreshing) return;
    setRefreshing(true);
    setErrorMsg("");
    try {
      const updated = await refreshAccount(false);
      if (updated) {
        setAvatarBroken(false);
        notify(t("mcugAuth.profileRefreshed"));
      }
    } finally {
      setRefreshing(false);
    }
  };

  const handleSave = async () => {
    if (saving) return;
    const trimmedNick = nickname.trim();
    if (!trimmedNick) {
      setErrorMsg(t("mcugAuth.nicknameRequired"));
      return;
    }
    const patch: {
      nickname?: string;
      bio?: string;
      qqNumber?: string;
      mcUsername?: string;
    } = {};
    if (trimmedNick !== user.nickname) patch.nickname = trimmedNick;
    if (bio.trim() !== user.bio) patch.bio = bio.trim();
    if (qqNumber.trim() !== user.qqNumber) patch.qqNumber = qqNumber.trim();
    if (mcUsername.trim() !== user.mcUsername) patch.mcUsername = mcUsername.trim();
    if (Object.keys(patch).length === 0) return;

    setSaving(true);
    setErrorMsg("");
    try {
      const updated = await updateMcugProfile(patch);
      setUser(updated);
      notify(t("mcugAuth.profileSaved"));
    } catch (error) {
      const code = (error as { code?: string } | null)?.code;
      if (code === "AUTH_REQUIRED") {
        clearOnUnauthorized();
        notify(t("mcugAuth.sessionExpired"));
      } else {
        setErrorMsg(error instanceof Error ? error.message : String(error));
      }
    } finally {
      setSaving(false);
    }
  };

  const handleReset = () => {
    setNickname(user.nickname);
    setMcUsername(user.mcUsername);
    setQqNumber(user.qqNumber);
    setBio(user.bio);
    setErrorMsg("");
  };

  const handleLogout = async () => {
    if (loggingOut) return;
    setLoggingOut(true);
    try {
      await logoutMcugAccount();
      setUser(null);
      notify(t("mcugAuth.loggedOut"));
    } finally {
      setLoggingOut(false);
    }
  };

  const showAvatar = Boolean(user.avatarUrl && !avatarBroken);

  return (
    <div className="settings-cards mcug-account-settings">
      <input
        ref={fileInputRef}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        className="mcug-hidden-input"
        onChange={(event) => void handleAvatarSelected(event)}
      />

      {/* 头像区块（图二样式：左侧大圆头像 + 右侧竖排操作按钮） */}
      <section className="mcug-set-block">
        <h3 className="mcug-set-heading">{t("mcugAuth.settingsAvatarHeading")}</h3>
        <div className="mcug-set-avatar-row">
          <div className="mcug-set-avatar-circle">
            {showAvatar ? (
              <img
                src={user.avatarUrl}
                alt={user.nickname}
                draggable={false}
                onError={() => setAvatarBroken(true)}
              />
            ) : (
              <span className="mcug-set-avatar-initial">{initialChar(user.nickname)}</span>
            )}
          </div>
          <div className="mcug-set-avatar-actions">
            <button
              type="button"
              className="btn mcug-set-pill-btn"
              disabled={uploadingAvatar}
              onClick={() => fileInputRef.current?.click()}
            >
              <svg
                className="mcug-set-btn-icon"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
                aria-hidden="true"
              >
                <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                <polyline points="17 8 12 3 7 8" />
                <line x1="12" y1="3" x2="12" y2="15" />
              </svg>
              {uploadingAvatar ? t("common.loading") : t("mcugAuth.uploadAvatarBtn")}
            </button>
            <button
              type="button"
              className={`btn mcug-set-pill-btn${refreshing ? " is-spinning" : ""}`}
              disabled={refreshing}
              onClick={() => void handleRefresh()}
            >
              <SvgIcon src={refreshIcon} className="mcug-set-btn-icon" />
              {t("mcugAuth.refreshProfileBtn")}
            </button>
          </div>
        </div>
        <p className="muted">{t("mcugAuth.avatarCompressHint")}</p>
      </section>

      {/* 用户名与绑定信息 */}
      <section className="mcug-set-block">
        <h3 className="mcug-set-heading">{t("mcugAuth.settingsIdentityHeading")}</h3>
        <div className="mcug-set-field-grid">
          <label className="field">
            <span className="field-label">{t("mcugAuth.nicknameLabel")}</span>
            <AppInput
              maxLength={40}
              value={nickname}
              placeholder={t("mcugAuth.nicknamePlaceholder")}
              onChange={(event) => setNickname(event.target.value)}
            />
          </label>
          <label className="field">
            <span className="field-label">{t("mcugAuth.mcUsernameLabel")}</span>
            <AppInput
              maxLength={32}
              value={mcUsername}
              placeholder="Steve"
              onChange={(event) => setMcUsername(event.target.value)}
            />
          </label>
          <label className="field">
            <span className="field-label">{t("mcugAuth.qqNumberLabel")}</span>
            <AppInput
              maxLength={20}
              value={qqNumber}
              placeholder={t("mcugAuth.qqNumberPlaceholder")}
              onChange={(event) => setQqNumber(event.target.value)}
            />
          </label>
          <label className="field">
            <span className="field-label">{t("mcugAuth.emailLabel")}</span>
            <AppInput value={user.email} disabled />
          </label>
        </div>
      </section>

      {/* 简介区块（图二样式：圆角文本框 + N/160 计数器 + 简短说明） */}
      <section className="mcug-set-block">
        <h3 className="mcug-set-heading">{t("mcugAuth.bioLabel")}</h3>
        <textarea
          className="input mcug-set-bio-input"
          rows={4}
          maxLength={BIO_MAX_LEN}
          value={bio}
          placeholder={t("mcugAuth.bioPlaceholder")}
          onChange={(event) => setBio(event.target.value)}
        />
        <div className="mcug-set-bio-meta">
          <span className="mcug-set-bio-count">
            {bio.length}/{BIO_MAX_LEN}
          </span>
          <span className="muted">{t("mcugAuth.bioSettingsHint")}</span>
        </div>
      </section>

      {errorMsg ? <p className="mcug-error-text">{errorMsg}</p> : null}

      {/* 保存与账号操作 */}
      <div className="mcug-set-footer">
        <div className="mcug-set-footer-left">
          <button
            type="button"
            className="btn primary"
            disabled={!dirty || saving}
            onClick={() => void handleSave()}
          >
            {saving ? t("common.loading") : t("mcugAuth.saveProfileBtn")}
          </button>
          {dirty ? (
            <button
              type="button"
              className="btn ghost"
              disabled={saving}
              onClick={handleReset}
            >
              {t("mcugAuth.resetProfileBtn")}
            </button>
          ) : null}
        </div>

        <div className="mcug-set-footer-right">
          <button
            type="button"
            className="btn ghost"
            onClick={() => void openExternalUrl("https://www.mcug.cn/user")}
          >
            {t("mcugAuth.openPortal")}
            <SvgIcon src={jumpIcon} className="mcug-set-btn-icon" />
          </button>
          <button
            type="button"
            className="btn ghost mcug-logout-btn"
            disabled={loggingOut}
            onClick={() => void handleLogout()}
          >
            {loggingOut ? t("mcugAuth.loggingOut") : t("mcugAuth.logout")}
          </button>
        </div>
      </div>
    </div>
  );
}
