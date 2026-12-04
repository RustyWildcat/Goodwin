import type { Language } from "./words";

export interface PluginFrameContext {
  entry: string;
  styles: string[];
  pageId: string;
  language: Language;
  view: "page" | "now";
}

export type PluginFrameEvent =
  | { type: "ready" | "failed" }
  | { type: "resize"; height: number }
  | { type: "active" | "dirty"; value: boolean }
  | { type: "navigate"; path: string }
  | { type: "request"; id: number; path: string; method?: string; body?: unknown };

export type PluginFrameReply = { id: number; ok: true; value: unknown } | { id: number; ok: false; error: string };
