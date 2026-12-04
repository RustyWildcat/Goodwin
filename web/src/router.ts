import { createRouter } from "@solidjs/router";
import { ProfilesPage } from "./pages/profiles/ProfilesPage";
import { ChatPage } from "./pages/now/ChatPage";
import { NowPage } from "./pages/now/NowPage";
import { SettingsPage } from "./pages/settings/SettingsPage";
import { settingsPath, settingsSectionPath, settingsSections } from "./pages/settings/sections";
import { PluginsPage } from "./pages/plugins/PluginsPage";
import { ExtensionPage } from "./pages/plugins/ExtensionPage";
import { PluginSettingsRoute } from "./pages/plugins/PluginSettingsPage";
import { SetupPage } from "./pages/setup/SetupPage";
import { VoiceRequestPage } from "./pages/station/VoiceRequestPage";
import { StationPage } from "./pages/station/StationPage";
import { setupPath, stationPath } from "./helpers/readiness";

export const pluginsPath = "/plugins";

export const PanelRouter = createRouter({
  routes: [
    { path: "/", component: NowPage },
    { path: "/profiles", component: ProfilesPage },
    { path: "/voice", component: VoiceRequestPage },
    { path: "/chat", component: ChatPage },
    { path: setupPath, component: SetupPage },
    { path: stationPath, component: StationPage },
    // Sharing the route keeps settings drafts mounted while switching sections.
    { path: [settingsPath, ...settingsSections.map(section => settingsSectionPath(section.id))], component: SettingsPage },
    { path: pluginsPath, component: PluginsPage },
    { path: "/plugins/:id/settings", component: PluginSettingsRoute },
    { path: ["/plugins/:id", "/plugins/:id/*rest"], component: ExtensionPage },
  ],
});

