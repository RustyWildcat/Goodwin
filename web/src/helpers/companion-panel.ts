import type { ConnectionProfile } from "../pages/profiles/profiles";

type CompanionTarget = { origin: string; profiles: ConnectionProfile[] };
type Invitation = {
  invitation: { url: string; home: string; code: string };
  expires: number;
  certificate: string;
};
const invitationKey = "goodwin-companion-invitation";
let target: CompanionTarget | undefined;

export async function connectCompanionPanel() {
  const response = await fetch("/companion/target", { cache: "no-store" });
  if (!response.ok) throw Error("Companion panel unavailable");
  target = await response.json() as CompanionTarget;
}

export function companionPanel() { return target; }
export function panelLocation() { return target ? new URL(target.origin) : window.location; }

export async function transferCompanionInvitation(profile: ConnectionProfile, invitation: Invitation) {
  const response = await fetch("/companion/invite-speaker", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(profile.id),
  });
  if (!response.ok) throw Error("Speaker unavailable");
  const { url, origin } = await response.json() as { url: string; origin: string };
  sessionStorage.setItem(invitationKey, JSON.stringify({ origin, invitation }));
  window.location.assign(url);
}

export function takeCompanionInvitation(): Invitation | undefined {
  if (!target) return;
  const raw = sessionStorage.getItem(invitationKey);
  if (!raw) return;
  const transfer = JSON.parse(raw) as { origin: string; invitation: Invitation };
  if (transfer.origin !== target.origin) return;
  sessionStorage.removeItem(invitationKey);
  return transfer.invitation.expires * 1000 > Date.now() ? transfer.invitation : undefined;
}
