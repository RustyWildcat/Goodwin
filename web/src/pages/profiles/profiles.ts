export type ProfileMode = "speaker" | "server";

export interface ConnectionProfile { id: string; mode: ProfileMode; name: string; address: string; certificate?: string }
export interface Selection { profiles: ConnectionProfile[]; activeId?: string }
export const storageKey = "goodwin.profiles.v1";

export function profileAddress(input: string, mode: ProfileMode) {
  const value = input.trim();
  if (!value || /[\s\\]/.test(value)) return;
  const scheme = mode === "server" ? "wss:" : "http:";
  try {
    const url = new URL(value.includes("://") ? value : scheme + "//" + value);
    const allowed = mode === "server" ? ["wss:", "https:"] : ["http:", "https:"];
    if (!allowed.includes(url.protocol) || !url.hostname || url.username || url.password || url.search || url.hash || url.port === "0") return;
    return url;
  } catch { return; }
}

export function readSelection(raw = localStorage.getItem(storageKey)): Selection {
  if (!raw) return { profiles: [] };
  const saved = JSON.parse(raw);
  if (!Array.isArray(saved.profiles)) throw Error("profiles");
  const profiles: ConnectionProfile[] = saved.profiles;
  if (!profiles.every(p => p && typeof p.id === "string" && typeof p.name === "string" && typeof p.address === "string"
    && (p.certificate === undefined || typeof p.certificate === "string")
    && (p.mode === "speaker" || p.mode === "server") && profileAddress(p.address, p.mode))) throw Error("profiles");
  return { profiles, activeId: profiles.find(p => p.id === saved.activeId)?.id ?? profiles[0]?.id };
}

export function panelAddress(profile: ConnectionProfile, controls = false) {
  const url = profileAddress(profile.address, profile.mode);
  if (url?.protocol === "wss:") url.protocol = "https:";
  if (controls && profile.mode === "speaker" && url?.pathname === "/") url.pathname = "/station";
  return url?.href;
}
