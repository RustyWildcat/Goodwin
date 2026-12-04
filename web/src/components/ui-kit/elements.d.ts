import type { JSX } from "@solidjs/web/jsx-runtime";

declare module "@solidjs/web/jsx-runtime" {
  namespace JSX {
    interface IntrinsicElements {
      "gw-button": JSX.HTMLAttributes<HTMLElement> & {
        type?: "button" | "submit" | "reset";
        form?: string;
        name?: string;
        value?: string;
        variant?: "primary" | "secondary" | "quiet" | "danger" | "icon";
        disabled?: boolean;
        busy?: boolean;
      };
      "gw-mark": JSX.HTMLAttributes<HTMLElement>;
      "gw-playback-icon": JSX.HTMLAttributes<HTMLElement> & { command: "play" | "pause" | "skip_prev" | "skip_next"; state?: "ready" | "busy" };
      "gw-record-cover": JSX.HTMLAttributes<HTMLElement>;
      "gw-icon": JSX.HTMLAttributes<HTMLElement> & { name: import("../icons").IconName; size?: number };
      "gw-text": JSX.HTMLAttributes<HTMLElement> & { align?: "center" | "start"; metrics?: "custom"; kind?: "large-title" | "label" | "emphasis" | "title" | "section" | "body" | "action" | "caption" | "code" };
      "gw-surface": JSX.HTMLAttributes<HTMLElement> & {
        tone?: "card" | "subtle" | "selected" | "canvas" | "pending" | "error" | "primary" | "primary-hover" | "primary-pressed" | "hover" | "danger";
        border?: "none" | "divider" | "control" | "accent";
      };
      "gw-slider": JSX.HTMLAttributes<HTMLElement>;
      "gw-indicator": JSX.HTMLAttributes<HTMLElement> & { tone?: "neutral" | "active" | "pending" | "error" };
      "gw-caret": JSX.HTMLAttributes<HTMLElement>;
      "gw-sheet-handle": JSX.HTMLAttributes<HTMLElement>;
      "gw-scrim": JSX.HTMLAttributes<HTMLElement> & { opacity?: "28" | "32" };
      "gw-amplitude": JSX.HTMLAttributes<HTMLElement>;
      "gw-switch": JSX.HTMLAttributes<HTMLElement> & { density?: "compact" };
      "gw-divider": JSX.HTMLAttributes<HTMLElement>;
      "gw-card": JSX.HTMLAttributes<HTMLElement>;
      "gw-save-actions": JSX.HTMLAttributes<HTMLElement>;
      "gw-nav-marker": JSX.HTMLAttributes<HTMLElement>;
      "gw-track": JSX.HTMLAttributes<HTMLElement>;
      "gw-fill": JSX.HTMLAttributes<HTMLElement>;
      "gw-thumb": JSX.HTMLAttributes<HTMLElement> & { kind?: "slider" | "switch" };
      "gw-disclosure": JSX.HTMLAttributes<HTMLElement>;
      "gw-field": JSX.HTMLAttributes<HTMLElement>;
      "gw-status": JSX.HTMLAttributes<HTMLElement> & { tone?: "neutral" | "pending" | "success" | "error" };
      "gw-inline-error": JSX.HTMLAttributes<HTMLElement>;
      "gw-empty-state": JSX.HTMLAttributes<HTMLElement>;
      "gw-message": JSX.HTMLAttributes<HTMLElement> & { from: "user" | "assistant" };
    }
  }
}
