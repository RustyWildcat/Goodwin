export const settingsPath = "/settings";

export const settingsSections = [
  { group: "voiceSettings", id: "assistant", title: "assistant", description: "assistantDescription" },
  { group: "voiceSettings", id: "activation", title: "activation", description: "activationDescription" },
  { group: "voiceSettings", id: "sound", title: "sound", description: "soundDescription" },
  { group: "station", id: "network", title: "wifi", description: "wifiDescription" },
  { group: "station", id: "panel", title: "panelAccess", description: "panelPreferencesDescription" },
  { group: "station", id: "home-server", title: "homeServer", description: "homeServerDescription" },
  { group: "maintenance", id: "diagnostics", title: "diagnostics", description: "diagnosticsDescription" },
  { group: "maintenance", id: "update", title: "coreUpdate", description: "coreUpdateDescription" },
] as const;

export function settingsSectionPath(section: typeof settingsSections[number]["id"]) {
  return `${settingsPath}/${section}` as const;
}

export function isSettingsPath(pathname: string) {
  const path = pathname.replace(/\/$/, "");
  return path === settingsPath || settingsSections.some(section => path === settingsSectionPath(section.id));
}
