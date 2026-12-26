import { compileFlightInput } from "./build-flight.mjs";
import { defineConfig } from "vite";
import { resolve } from "node:path";
import { gzipSync } from "node:zlib";
import { existsSync, readFileSync } from "node:fs";
import { createHash } from "node:crypto";

// Keep the solver and matching wasm-bindgen glue in a single lazy asset.
// The campaign allowlist ships original-*.js. No external runtime fetches.
function elements(): import("vite").Plugin {
  const root = resolve(import.meta.dirname, "../../target/franken-lab");
  const wasm = resolve(root, "dist/carpet_franken_bg.wasm");
  if (!existsSync(wasm)) {
    console.warn("Using local field kernels. Build FrankenSim with bash crates/elemental/build-solver.sh");
    return { name: "elements-fallback" };
  }
  const licenses = ["frankensim","asupersync"].map(repo =>
    readFileSync(resolve(root, "vendor", repo, "LICENSE"), "utf8").replace(/^/gm, "// ")).join("\n");
  const glue = readFileSync(resolve(root, "dist/carpet_franken.js"), "utf8");
  const bytes = readFileSync(wasm).toString("base64");
  const source = [licenses, glue,
    'export const create = () => __wbg_init({ module_or_path: Uint8Array.from(atob("' + bytes + '"), c => c.charCodeAt(0)) });'
  ].join("\n");
  const hash = createHash("sha256").update(source).digest("hex").slice(0,16);
  const fileName = "assets/original-elements-" + hash + ".js";
  return {
    name: "elemental-physics",
    config: () => ({ define: { __ELEMENTS__: JSON.stringify(fileName) } }),
    buildStart() {
      this.emitFile({ type: "asset", fileName, source });
    },
  };
}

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
  plugins: mode === "original" ? [elements()] : mode === "gates" ? [{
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
