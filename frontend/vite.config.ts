import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { readFile, readdir } from "node:fs/promises";
import manifest from "./libmedia-assets.json";

// Keep libmedia's prebuilt ESM chunks together: its workers resolve them relative
// to avplayer.js. Serving them directly also avoids rebundling the Wasm runtime.
async function libmediaFiles() {
  const esm = new URL("./node_modules/@libmedia/avplayer/dist/esm/", import.meta.url);
  const files = new Map<string, URL>();
  for (const name of await readdir(esm)) if (name.endsWith(".js")) files.set(name, new URL(name, esm));
  const cache = new URL(`./node_modules/.cache/libmedia-${manifest.version}/`, import.meta.url);
  for (const entry of manifest.files) files.set(`wasm/${entry.path}`, new URL(entry.path, cache));
  files.set("COPYING.LGPLv3", new URL("./node_modules/@libmedia/avplayer/COPYING.LGPLv3", import.meta.url));
  return files;
}

async function libmediaAsset(name: string, path: URL) {
  const bytes = await readFile(path);
  if (name !== "avplayer.js") return bytes;
  // libmedia 1.3.1 only enables its fast stream probe for live broadcasts.
  // Forward an explicit option so short MOVs can skip probe decoding while
  // retaining normal recorded-video duration, seeking and end-of-playback.
  const source = bytes.toString();
  const before = "fastOpen:r.isLive}";
  if (source.split(before).length !== 2) throw new Error("Review the libmedia fastOpen adapter before upgrading avplayer");
  return Buffer.from(source.replace(before, "fastOpen:r.isLive||r.formatOptions?.fastOpen===true}"));
}

export default defineConfig({
  base: "./",
  plugins: [react(), {
    name: "pixhelf-template",
    async generateBundle() {
      this.emitFile({ type: "asset", fileName: "assets/bridge/firstScreen.js", source: await readFile(new URL("./bridge/firstScreen.js", import.meta.url)) });
    },
    transformIndexHtml: { order: "post", handler(html) {
      const entry = html.match(/<script[^>]*src="[^"]*assets\/app\.js"[^>]*><\/script>/)?.[0];
      if (!entry) throw new Error("Missing React entry script");
      return html.replace(entry, "").replace(/<link rel="stylesheet" crossorigin href="\.\/assets\/app\.css"\s*\/>/, '<link rel="stylesheet" crossorigin href="./assets/app.css">')
        .replace("</body>", '<script defer fetchpriority="high" src="./assets/bridge/firstScreen.js"></script>\n' + entry.replace("<script", "<script data-pixhelf-entry") + "\n  </body>");
    } },
  }, {
    name: "libmedia-assets",
    async generateBundle() {
      for (const [name, path] of await libmediaFiles()) {
        this.emitFile({ type: "asset", fileName: `assets/libmedia/${name}`, source: await libmediaAsset(name, path) });
      }
    },
  }],
  build: {
    target: "es2022",
    outDir: "dist",
    emptyOutDir: true,
    cssCodeSplit: false,
    rollupOptions: {
      output: {
        entryFileNames: "assets/app.js",
        chunkFileNames: "assets/[name].js",
        assetFileNames: (asset) =>
          asset.name?.endsWith(".css") ? "assets/app.css" : "assets/[name][extname]",
      },
    },
  },
});
