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
 * Exit code 1 when the application count goes UP, so it can be wired into CI.
 * The vendored totals are printed as context, never as a failure.
 *
 * Why a baseline instead of "zero errors":
 *   tsconfig.json is now genuinely strict (noImplicitAny / noUnusedLocals /
 *   noUnusedParameters), which surfaced a real but large backlog. Demanding
 *   zero would make the gate red on day one and everyone would ignore it. The
 *   baseline turns it into a ratchet: the count can only ever go down.
 *
 * Usage:
 *   npm run typecheck            compare against the committed baseline
 *   npm run typecheck:baseline   accept the current count (only after a cleanup)
 */
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const OWNED_PREFIXES = ["src/t3-react/", "src/shared/", "src/lib/react/"];
const BASELINE_PATH = join(dirname(fileURLToPath(import.meta.url)), "typecheck-baseline.json");
const UPDATE_BASELINE = process.argv.includes("--update-baseline");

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

function printDiagnostics() {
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
}

function readBaseline() {
  try {
    if (!existsSync(BASELINE_PATH)) return null;
    const parsed = JSON.parse(readFileSync(BASELINE_PATH, "utf8"));
    return typeof parsed?.ownedErrors === "number" ? parsed : null;
  } catch {
    return null;
  }
}

function writeBaseline(count) {
  writeFileSync(
    BASELINE_PATH,
    `${JSON.stringify(
      {
        ownedErrors: count,
        ownedPrefixes: OWNED_PREFIXES,
        updatedAt: new Date().toISOString(),
        note:
          "Accepted TypeScript error count for src/t3-react, src/shared and src/lib/react. " +
          "Lower it with `npm run typecheck:baseline`. Never raise it — fix the code instead.",
      },
      null,
      2
    )}\n`
  );
}

const accepted = readBaseline()?.ownedErrors ?? null;

console.log(
  `typecheck: ${owned.length} error(s) in application code` +
    (accepted === null ? "" : ` — accepted baseline ${accepted}`)
);
if (vendored > 0) {
  console.log(
    `typecheck: ${vendored} pre-existing error(s) in vendored trees (src/lib/eez-studio, src/lib/vue, src/lib/t3-hvac) — not counted`
  );
}

if (owned.length > 0) printDiagnostics();

if (UPDATE_BASELINE) {
  writeBaseline(owned.length);
  console.log(`\ntypecheck: baseline set to ${owned.length} → ${BASELINE_PATH}`);
  process.exit(0);
}

// First run (or a missing file): seed the baseline from the current count and
// let the build through. Commit the file so the next run can compare against it.
if (accepted === null) {
  writeBaseline(owned.length);
  console.log(`\ntypecheck: no baseline yet — seeded scripts/typecheck-baseline.json with ${owned.length}.`);
  console.log("typecheck: commit that file so this check can start failing on regressions.");
  process.exit(0);
}

if (owned.length > accepted) {
  console.log(
    `\ntypecheck: FAILED — ${owned.length - accepted} new error(s) over the accepted baseline of ${accepted}.`
  );
  process.exit(1);
}

if (owned.length < accepted) {
  console.log(
    `\ntypecheck: ${accepted - owned.length} error(s) fixed. Run \`npm run typecheck:baseline\` to lock the gain in.`
  );
  process.exit(0);
}

console.log("\ntypecheck: no regressions");
process.exit(0);
