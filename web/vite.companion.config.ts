import solid from "@solidjs/vite-plugin";
import { defineConfig } from "vite";

export default defineConfig({
  resolve: { dedupe: ["solid-js", "@solidjs/web"] },
  plugins: [solid(), {
    name: "companion-entry",
    transformIndexHtml: {
      order: "pre",
      handler: html => html.replace("/src/main.tsx", "/src/companion.tsx"),
    },
  }],
  build: {
    assetsInlineLimit: 64_000,
    outDir: "../companion/build/tauri-ui",
    emptyOutDir: true,
    rolldownOptions: {
      input: {
        launcher: "index.html",
        panel: "companion-panel.html",
        plugin: "companion-plugin.html",
        "plugin-runtime-v1": "src/helpers/plugin-runtime.ts",
        "openrouter-models": "src/helpers/openrouter-worker.ts",
      },
      preserveEntrySignatures: "allow-extension",
      output: {
        entryFileNames: chunk => ["plugin-runtime-v1", "openrouter-models"].includes(chunk.name)
          ? "[name].js"
          : "assets/[name]-[hash].js",
      },
    },
  },
});
