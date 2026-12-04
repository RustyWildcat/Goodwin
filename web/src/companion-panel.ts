import { loadCompanionPlugin } from "./helpers/companion-plugins";
import { connectCompanionPanel } from "./helpers/companion-panel";
import { useCompanionPlugins } from "./helpers/plugins";
import { initialLanguage, words } from "./helpers/words";

useCompanionPlugins(loadCompanionPlugin);
void connectCompanionPanel().then(() => import("./main")).catch(() => {
  const t = words[initialLanguage()];
  const status = document.createElement("main");
  status.className = "gw-page";
  const message = document.createElement("p");
  message.setAttribute("role", "alert");
  message.textContent = t.profiles.deviceOpenFailed;
  const profiles = document.createElement("a");
  profiles.href = "/profiles";
  profiles.textContent = t.profiles.title;
  status.append(message, profiles);
  document.getElementById("app")?.replaceChildren(status);
});
