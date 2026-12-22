import { pickFolder } from "../../api/commands/pathPicker";
import { useI18n } from "../../i18n";
import { useToast } from "../../shell/toast";

interface GameDirectoryListProps {
  roots: readonly string[];
  activeRoot: string;
  pending: boolean;
  onOpen: (path: string) => void;
}

export default function GameDirectoryList({ roots, activeRoot, pending, onOpen }: GameDirectoryListProps) {
  const { notify } = useToast();
  const { t } = useI18n();

  const addDirectory = async () => {
    try {
      const path = await pickFolder({ title: t("home.pickRootTitle") });
      if (path) onOpen(path);
    } catch (error) {
      notify(error instanceof Error ? error.message : t("home.pickRootFailed"));
    }
  };

  return (
    <div className="im-all">
      <div className="im-directory-header">
        <h1 className="page-title">{t("instances.gameRoots")}</h1>
        <button type="button" className="btn primary" disabled={pending} onClick={() => void addDirectory()}>
          {t("instances.addGameRootBtn")}
        </button>
      </div>
      {roots.length === 0 ? <p className="muted">{t("instances.noGameRootsAdded")}</p> : null}
      <div className="im-all-list">
        {roots.map((path) => (
          <div key={path} className={`im-all-item${path === activeRoot ? " is-current" : ""}`}>
            <button
              type="button"
              className="im-all-main"
              disabled={pending}
              aria-current={path === activeRoot}
              onClick={() => onOpen(path)}
            >
              <span className="im-all-text">
                <span className="im-directory-path">{path}</span>
                {path === activeRoot ? <span className="im-all-sub">{t("instances.currentGameRoot")}</span> : null}
              </span>
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}
