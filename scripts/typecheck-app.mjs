#!/usr/bin/env node
/**
 * Type-check gate for the code this team writes.
 *
 * `tsc -p tsconfig.json` covers the whole repository, including three vendored
 * trees (src/lib/eez-studio, src/lib/vue, src/lib/t3-hvac) that carry ~14.6k
 * pre-existing errors of their own. As a gate that number never moves, so the
 * signal is lost.
 *
 * This script runs the same compiler over the same project and then keeps only
 * the diagnostics that belong to application code:
 *
 *   src/t3-react/**      the React app
 *   src/shared/**        the cross-platform layer
 *   src/lib/react/**     the React type package
 *
 * Exit code 1 when any of those has an error, so it can be wired into CI.
 * The vendored totals are printed as context, never as a failure.
 *
 * Usage:  npm run typecheck        (or: node scripts/typecheck-app.mjs)
 */
import { spawnSync } from "node:child_process";

const OWNED_PREFIXES = ["src/t3-react/", "src/shared/", "src/lib/react/"];

const isWindows = process.platform === "win32";
const result = spawnSync(
  isWindows ? "npx.cmd" : "npx",
  ["tsc", "-p", "tsconfig.json", "--noEmit", "--pretty", "false"],
  { encoding: "utf8", shell: isWindows, maxBuffer: 64 * 1024 * 1024 }
);

if (result.error) {
  console.error(`typecheck: could not run tsc — ${result.error.message}`);
  process.exit(2);
}

const output = `${result.stdout ?? ""}${result.stderr ?? ""}`;
const errorLines = output
  .split(/\r?\n/)
  .filter(line => /error TS\d+/.test(line));

const owned = errorLines.filter(line => {
  const file = line.split("(")[0].trim();
  return OWNED_PREFIXES.some(prefix => file.startsWith(prefix));
});
const vendored = errorLines.length - owned.length;

const byFile = new Map();
for (const line of owned) {
  const file = line.split("(")[0].trim();
  byFile.set(file, (byFile.get(file) ?? 0) + 1);
}

console.log(`typecheck: ${owned.length} error(s) in application code`);
if (vendored > 0) {
  console.log(
    `typecheck: ${vendored} pre-existing error(s) in vendored trees (src/lib/eez-studio, src/lib/vue, src/lib/t3-hvac) — not counted`
  );
}

if (owned.length > 0) {
  const worst = [...byFile.entries()].sort((a, b) => b[1] - a[1]).slice(0, 10);
  console.log("\nFiles with the most errors:");
  for (const [file, count] of worst) {
    console.log(`  ${String(count).padStart(4)}  ${file}`);
  }
  console.log("\nFirst 40 diagnostics:");
  for (const line of owned.slice(0, 40)) {
    console.log(`  ${line}`);
  }
  if (owned.length > 40) {
    console.log(`  … ${owned.length - 40} more`);
  }
  process.exit(1);
}

console.log("typecheck: clean");
process.exit(0);
