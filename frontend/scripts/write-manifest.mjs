import { createHash } from "node:crypto";
import { readFile, readdir, writeFile } from "node:fs/promises";
import { join, resolve, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(process.argv[2] ?? fileURLToPath(new URL("../dist", import.meta.url)));
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
async function collect(path) {
  const entries = await readdir(path, { withFileTypes: true });
  return (await Promise.all(entries.map(entry => entry.isDirectory()
    ? collect(join(path, entry.name)) : [join(path, entry.name)]))).flat();
}
const files = {};
for (const path of [...await collect(join(root, "assets")), join(root, "index.html")].sort()) {
  files[relative(root, path).replaceAll("\\", "/")] = hash(await readFile(path));
}
// Match the backend's bundle integrity and revision calculation.
const app = Object.entries(files).sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)
  .filter(([name]) => name !== "assets/app.css").map(([name, digest]) => `${name}\0${digest}\n`).join("");
await writeFile(join(root, "manifest.json"), JSON.stringify({ version: 1,
  app: hash(app).slice(0, 16), css: files["assets/app.css"].slice(0, 16), files }, null, 2) + "\n");
