// Builds crates/glassdeck-preview for the webview and writes its bindings to src/generated/glassdeck-preview.
import { spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const desktop = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(desktop, "../..");
const out = resolve(desktop, "src/generated/glassdeck-preview");

function run(command, args) {
  const result = spawnSync(command, args, { cwd: repo, stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" });
  if (result.error) throw new Error(`running ${command}: ${result.error.message}`);
  if (result.status !== 0) throw new Error(`${command} ${args.join(" ")} failed with exit code ${result.status}`);
  return result.stdout;
}

const messages = run("cargo", ["build", "--release", "--target", "wasm32-unknown-unknown", "-p", "glassdeck-preview", "--message-format=json-render-diagnostics"]);
const wasm = messages
  .split("\n")
  .filter((line) => line.startsWith("{"))
  .map((line) => JSON.parse(line))
  .filter((m) => m.reason === "compiler-artifact" && m.target.name === "glassdeck_preview")
  .flatMap((m) => m.filenames)
  .find((file) => file.endsWith(".wasm"));
if (!wasm) throw new Error("cargo built no glassdeck_preview.wasm");

run("wasm-bindgen", ["--target", "web", "--out-dir", out, wasm]);
