import DemoBadge from "./demo/DemoBadge";
import { isDemoMode } from "./api/invoke";
import { CommunitySubmitWindow } from "./pages/discover/CommunitySubmitWindow";
import ErrorBoundary from "./shell/ErrorBoundary";
import GlobalTooltip from "./shell/GlobalTooltip";
import { PackImportWindow } from "./shell/PackImport";
import Shell from "./shell/Shell";
import { ToastProvider } from "./shell/toast";
import { LauncherProvider } from "./state/launcher";
import { McugAccountProvider } from "./state/mcugAccount";
import { PluginContributionsProvider } from "./state/pluginContributions";
import { PluginExtensionsProvider } from "./state/pluginExtensions";
import { I18nProvider } from "./i18n";

export default function App() {
  const params = new URLSearchParams(window.location.search);
  const packImport = params.get("pack-import") === "1";
  const communitySubmit = params.has("community-submit");
  return (
    <PluginContributionsProvider>
      <I18nProvider>
        <ToastProvider>
          {packImport ? (
            <PackImportWindow />
          ) : communitySubmit ? (
            <CommunitySubmitWindow />
          ) : (
            <LauncherProvider>
              <McugAccountProvider>
                <PluginExtensionsProvider>
                  <ErrorBoundary>
                    <Shell />
                  </ErrorBoundary>
                </PluginExtensionsProvider>
              </McugAccountProvider>
              <GlobalTooltip />
              {isDemoMode() ? <DemoBadge /> : null}
            </LauncherProvider>
          )}
        </ToastProvider>
      </I18nProvider>
    </PluginContributionsProvider>
  );
}
