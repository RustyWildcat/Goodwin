import { createSignal } from "solid-js";
import { api, ApiError, apiOperation, type CatalogPlugin, type Plugin } from "../../helpers/api";
import { usePanel } from "../../helpers/panel";
import { errorLabel } from "../../helpers/words";

function matchesSource(plugin: Plugin, source: CatalogPlugin) {
  return source.id === plugin.id && (!plugin.repository || source.repository === plugin.repository);
}

function errorCode(error: unknown) {
  return error instanceof ApiError ? error.code : "internal";
}

export function createPluginUpdates() {
  const panel = usePanel();
  const words = () => panel.t().plugins;
  const [results, setResults] = createSignal<Map<string, { source?: CatalogPlugin; error?: string }>>();
  const [checking, setChecking] = createSignal(false);
  const [updating, setUpdating] = createSignal("");
  const [error, setError] = createSignal("");
  const busy = () => checking() || Boolean(updating()) || panel.pending() || !panel.reachable();

  async function check() {
    if (busy()) return;
    setChecking(true);
    setResults(undefined);
    setError("");
    try {
      const installed = panel.snapshot()?.plugins ?? [];
      const catalog = await api<CatalogPlugin[]>("plugin-registry");
      const repositories = new Set(installed.flatMap(plugin => {
        const source = catalog.find(entry => matchesSource(plugin, entry));
        return source?.compatible ? [source.repository] : [];
      }));
      const failures = new Map<string, string>();
      for (const repository of repositories) {
        try {
          await apiOperation<void>("plugin-registry", "POST", { action: "check", repository }, 210_000);
        } catch (reason) { failures.set(repository, errorCode(reason)); }
      }
      const refreshed = repositories.size ? await api<CatalogPlugin[]>("plugin-registry") : catalog;
      setResults(new Map(installed.map(plugin => {
        const source = refreshed.find(entry => matchesSource(plugin, entry));
        return [plugin.id, { source, error: source && failures.get(source.repository) }];
      })));
    } catch (reason) { setError(errorCode(reason)); }
    finally { setChecking(false); }
  }

  function candidate(plugin: Plugin) {
    const row = results()?.get(plugin.id);
    const source = row?.source;
    if (source?.compatible && !row?.error && source.update_status === "available" &&
        source.installed_version === plugin.version && matchesSource(plugin, source)) return source;
  }

  function message(plugin: Plugin) {
    const row = results()?.get(plugin.id);
    if (!row) return "";
    if (row.error) return errorLabel(panel.t(), row.error);
    const source = row.source;
    if (!source || !matchesSource(plugin, source)) return words().unknownUpdateSource;
    if (!source.compatible) return words().incompatible;
    if (source.version === plugin.version) return words().noUpdate;
    if (source.installed_version !== plugin.version) return "";
    if (source.update_status === "unordered") return words().unorderedVersions;
    return source.update_status === "current" ? words().noUpdate : "";
  }

  async function update(plugin: Plugin) {
    const source = candidate(plugin);
    if (!source || busy()) return;
    setUpdating(plugin.id);
    setError("");
    try {
      await panel.registryAction({ action: "install", id: plugin.id, repository: source.repository,
        version: source.version, from: plugin.version }, setError);
    } finally { setUpdating(""); }
  }

  const repository = (id: string) => results()?.get(id)?.source?.repository;
  return { check, update, candidate, message, repository, error, checking, updating, checked: () => Boolean(results()), busy };
}
