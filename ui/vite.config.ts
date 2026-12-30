import { defineConfig } from "vitest/config";
import { fixture } from "./dev/fixture.ts";

// `vite`                 talks to the dev host on 4790
// `vite --mode fixture`  answers from dev/fixture.ts; nothing of it can reach a build
export default defineConfig(({ mode, command }) => ({
  base: "./",
  oxc: { jsx: { runtime: "automatic", importSource: "preact" } },
  plugins: mode === "fixture" && command === "serve" ? [fixture()] : [],
  server: {
    host: "127.0.0.1",
    proxy: mode === "fixture" ? undefined : { "/ipc": "http://127.0.0.1:4790", "/events": "http://127.0.0.1:4790" },
  },
  build: { outDir: "dist", emptyOutDir: true, target: "chrome111", assetsInlineLimit: 0 },
  test: { include: ["tests/**/*.test.ts"], environment: "node" },
}));
