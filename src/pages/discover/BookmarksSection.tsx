import { useEffect, useState } from "react";
import { getContentDetail, listContentVersions, queueContentVersion, toggleBookmark, type ContentDetailInfo } from "../../api/commands/content";
import PathPrompt from "../../components/PathPrompt";
import { AppSelect } from "../../components/AppInput";
import { useI18n } from "../../i18n";
import { useNavigation } from "../../shell/navigation";
import { useToast } from "../../shell/toast";
import { useLauncher } from "../../state/launcher";
import { getCachedDetail, setCachedDetail } from "../download/searchCache";
import type { ContentItem, FavoriteInfo, ResourceVersionsInfo } from "../../types/launcher";
import "./BookmarksSection.css";

/** 发现页的收藏分区：收藏列表来自后端状态，安装与取消均通过命令提交。 */
export default function BookmarksSection() {
  const { overview, instances: instanceCatalog, bookmarks, refreshState } = useLauncher();
  const { openDownloadDetail } = useNavigation();
  const { notify } = useToast();
  const { t } = useI18n();
  const kindLabel = (kind: string): string => {
    if (kind === "mod" || kind === "modpack" || kind === "resourcepack" || kind === "shader" || kind === "datapack") {
      return t(`download.sections.${kind}`);
    }
    return kind;
  };
  const [selected, setSelected] = useState<FavoriteInfo | null>(null);
  const [versions, setVersions] = useState<ResourceVersionsInfo | null>(null);
  const [versionId, setVersionId] = useState("");
  const [mode, setMode] = useState("instance");
  const [hint, setHint] = useState("");
  const [folderPrompt, setFolderPrompt] = useState(false);
  const [details, setDetails] = useState<Record<string, ContentDetailInfo>>({});

  // 为收藏项异步补全项目图标与元信息（优先命中 searchCache，避免重复请求）
  useEffect(() => {
    if (!bookmarks || bookmarks.length === 0) return;
    let alive = true;
    const immediate: Record<string, ContentDetailInfo> = {};
    const pending: FavoriteInfo[] = [];
    for (const favorite of bookmarks) {
      const cached = getCachedDetail(favorite.id);
      if (cached) immediate[favorite.id] = cached;
      else pending.push(favorite);
    }
    if (Object.keys(immediate).length > 0) {
      setDetails((prev) => ({ ...prev, ...immediate }));
    }
    for (const favorite of pending) {
      void getContentDetail(favorite.id)
        .then((info) => {
          setCachedDetail(favorite.id, info);
          if (alive) setDetails((prev) => ({ ...prev, [favorite.id]: info }));
        })
        .catch(() => {
          // 离线或非 Modrinth 项目时静默保留文字首字母占位
        });
    }
    return () => {
      alive = false;
    };
  }, [bookmarks]);

  const openDetail = (favorite: FavoriteInfo) => {
    const info = details[favorite.id];
    const kind = favorite.kind || "mod";
    const item: ContentItem = {
      id: favorite.id,
      name: info?.title?.trim() || favorite.name,
      description: info?.description?.trim() || favorite.description,
      category: kind,
      author: "",
      downloads: info ? String(info.downloads) : "",
      icon: info?.iconUrl ?? "",
      tags: info ? [...info.categories, ...info.additionalCategories] : [],
      loaders: info?.loaders ?? [],
      gameVersions: info?.gameVersions ?? [],
    };
    openDownloadDetail({ item, category: kind });
  };

  if (!bookmarks) {
    return <div className="empty">{t("discover.bookmarks.loading")}</div>;
  }

  const openInstall = async (favorite: FavoriteInfo) => {
    setSelected(favorite);
    setVersions(null);
    setVersionId("");
    setMode("instance");
    setHint(t("discover.bookmarks.loadingVersions"));
    const result = await listContentVersions(favorite.id);
    setVersions(result);
    setVersionId(result.items[0]?.id ?? "");
    setHint(
      result.items.length === 0
        ? t("discover.bookmarks.noCompatVersions", { game: result.game, loader: result.loader })
        : t("discover.bookmarks.compatCount", { game: result.game, loader: result.loader, count: result.items.length }),
    );
  };

  const startInstall = async () => {
    if (!selected || !versions || versionId.length === 0) {
      notify(t("discover.bookmarks.selectVersionFirst"));
      return;
    }
    const localOnly = selected.kind === "modpack" || selected.kind === "datapack";
    if (localOnly || mode === "local") {
      setFolderPrompt(true);
      return;
    }
    // 安装到实例必须显式带上 instanceId：后端不会读"用户当前选中的实例"，
    // 否则切换实例后提交的旧请求会装错地方。
    const targetInstance = instanceCatalog?.items.find(
      (item) => item.id === overview?.selectedInstanceId && !item.isPlaceholder,
    );
    if (!targetInstance) {
      notify(t("discover.bookmarks.selectInstanceFirst"));
      return;
    }
    await queueContentVersion(versions.token, versionId, "instance", "", targetInstance.id);
    notify(t("discover.bookmarks.submittedToInstance", { name: targetInstance.displayName }));
  };

  const removeFavorite = async (favorite: FavoriteInfo) => {
    if (selected?.id === favorite.id) closeInstall();
    const result = await toggleBookmark(favorite.id, favorite.name, favorite.description, favorite.kind);
    await refreshState();
    notify(`${result.message} ${favorite.name}`);
  };

  const closeInstall = () => {
    setSelected(null);
    setVersions(null);
    setVersionId("");
    setHint("");
  };

  return (
    <>
      <section className="stack discover-section" style={{ gap: 10 }}>
        <div className="row" style={{ gap: 8 }}>
          <h2 className="h2">{t("discover.sections.bookmarks")}</h2>
          <span className="spacer" />
          <span className="muted">{t("discover.bookmarks.count", { count: bookmarks.length })}</span>
        </div>
        <p className="muted">{t("discover.bookmarks.hint")}</p>

        {bookmarks.length === 0 ? (
          <div className="empty">{t("discover.bookmarks.empty")}</div>
        ) : (
        <div className="stack" style={{ gap: 8 }}>
          {bookmarks.map((favorite) => {
              const detail = details[favorite.id];
              const iconUrl = detail?.iconUrl ?? "";
              return (
                <article className="card favorite-card" key={favorite.id}>
                  <button
                    type="button"
                    className="favorite-main"
                    onClick={() => openDetail(favorite)}
                  >
                    <div className="favorite-icon" aria-hidden="true">
                      {iconUrl ? (
                        <img src={iconUrl} alt="" loading="lazy" />
                      ) : (
                        <span>{favorite.name.slice(0, 1).toUpperCase()}</span>
                      )}
                    </div>
                    <div className="stack favorite-copy" style={{ gap: 2 }}>
                      <span className="favorite-name">{favorite.name}</span>
                      <span className="muted">
                        {kindLabel(favorite.kind)} · {t("discover.bookmarks.projectId", { id: favorite.id })}
                      </span>
                      {favorite.description.length > 0 ? (
                        <span className="muted favorite-desc">{favorite.description}</span>
                      ) : null}
                    </div>
                  </button>
                  <div className="favorite-actions">
                    <button type="button" className="btn ghost" onClick={() => openDetail(favorite)}>
                      {t("discover.bookmarks.viewDetail")}
                    </button>
                    <button type="button" className="btn primary" onClick={() => void openInstall(favorite)}>
                      {t("discover.bookmarks.chooseVersionInstall")}
                    </button>
                    <button type="button" className="btn ghost" onClick={() => void removeFavorite(favorite)}>
                      {t("discover.bookmarks.unbookmark")}
                    </button>
                  </div>
                </article>
              );
            })}

          {selected ? (
            <section className="card stack" style={{ gap: 8 }}>
              <h2 className="h2">{t("discover.bookmarks.installTitle", { name: selected.name })}</h2>
              <p className="muted">{hint}</p>
              {versions && versions.items.length > 0 ? (
                <>
                  <div className="version-list">
                    {versions.items.map((item) => (
                      <button
                        key={item.id}
                        type="button"
                        className={`list-item ${item.id === versionId ? "selected" : ""}`}
                        onClick={() => setVersionId(item.id)}
                      >
                        {item.name} · {item.files.join(", ")}
                      </button>
                    ))}
                  </div>
                  <AppSelect style={{ width: 200 }}
                    value={selected.kind === "modpack" || selected.kind === "datapack" ? "local" : mode}
                    onChange={(event) => setMode(event.target.value)}
                  >
                    {selected.kind === "modpack" || selected.kind === "datapack" ? (
                      <option value="local">{t("discover.bookmarks.downloadToDir")}</option>
                    ) : (
                      <>
                        <option value="instance">{t("discover.bookmarks.installToCurrentInstance")}</option>
                        <option value="local">{t("discover.bookmarks.downloadToDir")}</option>
                      </>
                    )}
                  </AppSelect>
                </>
              ) : null}
              <div className="row" style={{ gap: 8 }}>
                <button
                  type="button"
                  className="btn primary"
                  disabled={!versions || versions.items.length === 0}
                  onClick={() => void startInstall()}
                >
                  {t("discover.bookmarks.startDownload")}
                </button>
                <button type="button" className="btn ghost" onClick={closeInstall}>
                  {t("common.cancel")}
                </button>
              </div>
            </section>
          ) : null}
        </div>
        )}
      </section>

      {folderPrompt ? (
        <PathPrompt
          title={t("discover.bookmarks.chooseDirTitle")}
          label={t("discover.bookmarks.saveLocation")}
          initial="D:/Downloads"
          hint={t("discover.bookmarks.saveDirHint")}
          onCancel={() => setFolderPrompt(false)}
          onConfirm={(path) => {
            setFolderPrompt(false);
            if (!versions || versionId.length === 0) return;
            void queueContentVersion(versions.token, versionId, "local", path);
            notify(t("discover.bookmarks.downloadSubmitted"));
          }}
        />
      ) : null}
    </>
  );
}
