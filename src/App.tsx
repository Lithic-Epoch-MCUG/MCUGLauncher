import { ChakraProvider } from "@chakra-ui/react";
import DemoBadge from "./demo/DemoBadge";
import { isDemoMode } from "./api/invoke";
import ErrorBoundary from "./shell/ErrorBoundary";
import GlobalTooltip from "./shell/GlobalTooltip";
import { PackImportWindow } from "./shell/PackImport";
import Shell from "./shell/Shell";
import { ToastProvider } from "./shell/toast";
import { LauncherProvider } from "./state/launcher";
import { PluginContributionsProvider } from "./state/pluginContributions";
import { PluginExtensionsProvider } from "./state/pluginExtensions";
import { theme } from "./theme";
import { I18nProvider } from "./i18n";

export default function App() {
  const packImport = new URLSearchParams(window.location.search).get("pack-import") === "1";
  return (
    <ChakraProvider value={theme}>
      <PluginContributionsProvider>
        <I18nProvider>
          <ToastProvider>
            {packImport ? <PackImportWindow /> : <LauncherProvider>
              <PluginExtensionsProvider>
                <ErrorBoundary>
                  <Shell />
                </ErrorBoundary>
              </PluginExtensionsProvider>
              <GlobalTooltip />
              {isDemoMode() ? <DemoBadge /> : null}
            </LauncherProvider>}
          </ToastProvider>
        </I18nProvider>
      </PluginContributionsProvider>
    </ChakraProvider>
  );
}
