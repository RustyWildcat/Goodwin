import defaults from "../../../plugins/openai-compatible/openrouter-defaults.json";
import type { Capability, ModelCatalog } from "./api";

type SpeechOptions = { response_format?: { values?: string[] }; voice?: { values?: string[] } };
interface Entry {
  id?: string;
  name?: string;
  output_modalities?: { type?: string; supported_parameters?: SpeechOptions }[];
}

const paths: Record<Capability, string> = {
  chat: "/models?endpoints=%2Fapi%2Fv1%2Fchat%2Fcompletions",
  transcription: "/models?endpoints=%2Fapi%2Fv1%2Faudio%2Ftranscriptions",
  speech: "/audio/speech/models",
};

function valid(value: unknown, limit: number): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= limit && !/[\x00-\x1f\x7f]/.test(value);
}

async function load(stage: Capability): Promise<ModelCatalog> {
  if (!Object.hasOwn(paths, stage)) throw Error("Unknown catalog");
  const response = await fetch(defaults.base_url + paths[stage], {
    credentials: "omit", referrerPolicy: "no-referrer", redirect: "error", signal: AbortSignal.timeout(25_000),
  });
  if (!response.ok) throw Error("Catalog unavailable");
  const { data } = await response.json() as { data: Entry[] };
  const models: ModelCatalog["models"] = [];
  const ids = new Set<string>();
  for (const entry of data) {
    if (!valid(entry.id, 256) || entry.id.trim() !== entry.id || ids.has(entry.id)) continue;
    const options = entry.output_modalities?.find(item => item.type === "speech")?.supported_parameters;
    const formats = options?.response_format?.values;
    if (formats && !formats.includes("pcm")) continue;
    ids.add(entry.id);
    models.push({ id: entry.id, name: valid(entry.name, 256) ? entry.name : null,
      voices: options?.voice?.values?.filter(voice => valid(voice, 100)).slice(0, 100) });
  }
  const model = defaults[`${stage}_model`];
  if (!ids.has(model)) models.unshift({ id: model, name: null });
  return { models, available: true, default: model };
}

self.onmessage = ({ data }: MessageEvent<Capability>) => {
  void load(data).then(result => self.postMessage(result), () => self.postMessage(null));
};
