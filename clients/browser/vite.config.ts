import { compileFlightInput } from "./build-flight.mjs";
import { defineConfig } from "vite";
import { resolve } from "node:path";
import { gzipSync } from "node:zlib";
import { readFileSync } from "node:fs";

export default defineConfig(({ mode }) => ({
  define: mode === "original" || mode === "development"
    ? {
        __FLIGHT_INPUT_WASM__: JSON.stringify(compileFlightInput().toString("base64")),
        // Keep the generated programs auditable in source. Only the lazy
        // WebGPU module references the compressed payload.
        __OUTDOOR_WGSL__: JSON.stringify(gzipSync(JSON.stringify(JSON.parse(readFileSync(
          resolve(import.meta.dirname, "src/tribute/outdoor.wgsl.json"), "utf8"))), { level: 9 }).toString("base64")),
      }
    : {},
  base: mode === "gates" ? "./" : "/",
  publicDir: mode === "gates" ? false : "public",
  plugins: mode === "gates" ? [{
    name: "five-gates",
    buildStart() {
      this.emitFile({ type: "asset", fileName: "sim_arena_wasm.wasm",
        source: readFileSync(resolve(import.meta.dirname, "../../target/wasm32-unknown-unknown/release/sim_arena_wasm.wasm")) });
    }
  }] : mode === "hub" ? [{
    name: "hub-neural-policies",
    buildStart() {
      for (const name of ["duelist", "castle_rusher", "coop_wingman"]) {
        this.emitFile({ type: "asset", fileName: `mods/neural-wizards/${name}.carpetai`,
          source: readFileSync(resolve(import.meta.dirname, `../../mods/neural-wizards/${name}.carpetai`)) });
      }
    }
  }] : [],
  server: {
    host: "127.0.0.1",
    port: 8878,
    strictPort: true,
    proxy: { "/original-api": { target: "http://127.0.0.1:8881", changeOrigin: false, ws: true } }
  },
  preview: {
    host: "127.0.0.1",
    port: 8878,
    strictPort: true
  },
  build: {
    target: "es2023",
    outDir: mode === "gates" ? "../../target/gates/dist" : mode === "hub" ? "dist-hub" : "dist",
    sourcemap: mode !== "gates",
    rollupOptions: mode === "gates"
      ? { input: { gates: resolve(import.meta.dirname, "gates.html"), arena: resolve(import.meta.dirname, "arena.html") } }
      : mode === "hub"
      ? { input: { arena: resolve(import.meta.dirname, "arena.html") } }
      : mode === "original"
      ? { input: { original: resolve(import.meta.dirname, "original.html"),
        boot: resolve(import.meta.dirname, "boot.html"),
        authored: resolve(import.meta.dirname, "authored.html") } }
      : undefined
  }
}));
