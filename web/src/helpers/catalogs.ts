import { createSignal, onCleanup } from "solid-js";
import { apiOperation, ApiError } from "./api";

type Catalog<M> = { models: M[]; next?: number | null; tag?: string; available?: boolean };
type Cached = { expires: number; value: Promise<Catalog<unknown>> };
const pages = new Map<string, Cached>();
const lifetime = 15 * 60_000;
let queue = Promise.resolve();

export function clearCatalogCache() {
  pages.clear();
}

function fetchPage<T extends Catalog<unknown>>(key: string, route: string, result: string, publicList?: () => Promise<T>) {
  const cached = pages.get(key);
  if (cached && cached.expires > Date.now()) return cached.value as Promise<T>;
  const value = publicList ? publicList() : queue.then(async () => {
    for (let attempt = 0; ; attempt++) {
      try {
        return await apiOperation<T>(route, "GET", undefined, 95_000, result);
      } catch (error) {
        if (!(error instanceof ApiError) || !["busy", "plugin_busy", "wake_model_busy"].includes(error.code) || attempt >= 3) throw error;
        await new Promise(resolve => setTimeout(resolve, 750 * (attempt + 1)));
      }
    }
  });
  if (!publicList) queue = value.then(() => {}, () => {});
  if (pages.size >= 128) pages.delete(pages.keys().next().value!);
  pages.set(key, { value, expires: Date.now() + lifetime });
  const forget = () => { if (pages.get(key)?.value === value) pages.delete(key); };
  void value.then(page => { if (page.available === false) forget(); }, forget);
  return value;
}

export function createCatalogList<M, T extends Catalog<M>>() {
  const [catalog, setCatalog] = createSignal<T>();
  const [loading, setLoading] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  let generation = 0;
  let source: { route: string; revision: string; result: string; selected?: string; publicList?: () => Promise<T> } | undefined;
  let pending = false;
  onCleanup(() => { generation++; });

  async function load(offset: number) {
    if (!source || pending) return;
    const current = generation;
    pending = true;
    setLoading(true);
    setFailed(false);
    try {
      const params = new URLSearchParams({ offset: String(offset) });
      if (!offset && source.selected) params.set("selected", source.selected);
      const route = `${source.route}?${params}`;
      const page = await fetchPage<T>(`${source.revision}/${route}`, route, source.result, source.publicList);
      if (current !== generation) return;
      const previous = catalog();
      if (page.next != null && page.next <= offset) throw Error("Invalid catalog cursor");
      if (offset && previous?.tag !== page.tag) {
        clearCatalogCache();
        pending = false;
        return await load(0);
      }
      setCatalog(() => offset && previous ? { ...previous, next: page.next, models: [...previous.models, ...page.models] } : page);
    } catch {
      if (current === generation) setFailed(true);
    } finally {
      if (current === generation) { pending = false; setLoading(false); }
    }
  }

  function start(next?: typeof source) {
    generation++;
    pending = false;
    source = next;
    setCatalog(undefined);
    setFailed(false);
    setLoading(false);
    if (source) void load(0);
  }
  return { catalog, loading, failed, start, more: () => load(catalog()?.next ?? 0) };
}
