import type { Capability, ModelCatalog } from "./api";

export async function publicOpenRouterCatalog(stage: Capability): Promise<ModelCatalog> {
  const key = `goodwin-public-openrouter-v1-${stage}`;
  try {
    const saved = JSON.parse(sessionStorage.getItem(key) ?? "null");
    if (saved?.expires > Date.now() && Array.isArray(saved.catalog?.models)) return saved.catalog;
  } catch { /* Storage is optional in private browsing. */ }
  const worker = new Worker("/openrouter-models.js", { type: "module" });
  try {
    const catalog = await new Promise<ModelCatalog>((resolve, reject) => {
      worker.onmessage = ({ data }) => data ? resolve(data) : reject(Error("Catalog unavailable"));
      worker.onerror = () => reject(Error("Catalog worker unavailable"));
      worker.postMessage(stage);
    });
    try { sessionStorage.setItem(key, JSON.stringify({ catalog, expires: Date.now() + 15 * 60_000 })); }
    catch { /* The in-memory catalog is still usable. */ }
    return catalog;
  } finally { worker.terminate(); }
}
