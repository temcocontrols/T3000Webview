#!/usr/bin/env node
/**
 * Lint gate for the application code, with a per-rule ratchet.
 *
 * Why not just `eslint --max-warnings N`?
 *   A single total hides the shape of the debt. 619 `no-explicit-any` and 282
 *   `no-unused-vars` mean completely different things — one is a type-safety
 *   backlog you burn down file by file, the other is dead code. A per-rule
 *   ceiling lets each one move on its own, and blocks the specific mistake of
 *   "I'll add one more `any`, it's already 619 anyway".
 *
 * Rules:
 *   - any error-severity message fails, always;
 *   - any rule whose count rises above the committed baseline fails;
 *   - a rule that drops below its baseline is reported as a win (run
 *     `npm run lint:app:baseline` to lock it in).
 *
 * Usage:
 *   npm run lint:app            compare against the committed baseline
 *   npm run lint:app:baseline   accept the current counts (only after a cleanup)
 *   npm run lint:app:raw        plain eslint output, when you need the detail
 */
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const TARGETS = ["src/t3-react", "src/t3-vue", "src/t3-mobile", "src/shared"];
const EXTENSIONS = ".ts,.tsx";
const BASELINE_PATH = join(dirname(fileURLToPath(import.meta.url)), "lint-baseline.json");
const UPDATE_BASELINE = process.argv.includes("--update-baseline");
const TOP_FILES = 10;

const isWindows = process.platform === "win32";
const result = spawnSync(
  isWindows ? "npx.cmd" : "npx",
  ["eslint", "--ext", EXTENSIONS, ...TARGETS, "--format", "json"],
  { encoding: "utf8", shell: isWindows, maxBuffer: 128 * 1024 * 1024 }
);

if (result.error) {
  console.error(`lint-app: could not run eslint — ${result.error.message}`);
  process.exit(2);
}

/** @type {{ filePath: string, messages: { ruleId: string|null, severity: number, message: string }[] }[]} */
let report;
try {
  report = JSON.parse(result.stdout || "[]");
} catch {
  console.error("lint-app: eslint did not return JSON. Run `npm run lint:app:raw` to see why.");
  if (result.stderr) console.error(result.stderr.trim().split(/\r?\n/).slice(-10).join("\n"));
  process.exit(2);
}

const countsByRule = new Map();
const filesByRule = new Map();
let errorCount = 0;
let warningCount = 0;

for (const file of report) {
  for (const message of file.messages) {
    if (!message.ruleId) {
      // Fatal parse/parser errors carry no rule id — they are always blockers.
      errorCount++;
      continue;
    }
    if (message.severity === 2) errorCount++;
    else warningCount++;

    countsByRule.set(message.ruleId, (countsByRule.get(message.ruleId) ?? 0) + 1);

    if (!filesByRule.has(message.ruleId)) filesByRule.set(message.ruleId, new Map());
    const perFile = filesByRule.get(message.ruleId);
    const rel = relative(process.cwd(), file.filePath) || file.filePath;
    perFile.set(rel, (perFile.get(rel) ?? 0) + 1);
  }
}

function readBaseline() {
  try {
    if (!existsSync(BASELINE_PATH)) return null;
    const parsed = JSON.parse(readFileSync(BASELINE_PATH, "utf8"));
    return parsed && typeof parsed.rules === "object" && parsed.rules !== null ? parsed.rules : null;
  } catch {
    return null;
  }
}

function writeBaseline() {
  const rules = Object.fromEntries([...countsByRule.entries()].sort((a, b) => b[1] - a[1]));
  writeFileSync(
    BASELINE_PATH,
    `${JSON.stringify(
      {
        rules,
        scanned: TARGETS,
        extensions: EXTENSIONS,
        updatedAt: new Date().toISOString(),
        note:
          "Accepted lint findings per rule for the application code. " +
          "Lower a number by fixing the findings, then run `npm run lint:app:baseline`. " +
          "Never raise one — fix the code instead.",
      },
      null,
      2
    )}\n`
  );
}

const baseline = readBaseline();

// ── Report ────────────────────────────────────────────────────────────────────
console.log(
  `lint-app: ${errorCount} error(s), ${warningCount} warning(s) across ${report.length} file(s)`
);

const ordered = [...countsByRule.entries()].sort((a, b) => b[1] - a[1]);
const known = ordered.filter(([rule]) => baseline && rule in baseline);
const isNew = ordered.filter(([rule]) => !baseline || !(rule in baseline));

if (known.length > 0) {
  console.log("\n  current  baseline  rule");
  for (const [rule, count] of known) {
    const accepted = baseline[rule];
    const delta = count - accepted;
    const flag = delta > 0 ? `+${delta}` : delta < 0 ? `${delta}` : "";
    console.log(
      `  ${String(count).padStart(7)}  ${String(accepted).padStart(8)}  ${rule}${flag ? `  (${flag})` : ""}`
    );
  }
}

if (baseline && isNew.length > 0) {
  console.log("\n  New rule(s) with findings (not in the baseline):");
  for (const [rule, count] of isNew) console.log(`  ${String(count).padStart(7)}           ${rule}`);
}

// Where to start: the files carrying most of the largest remaining rule.
const worstRule = ordered[0]?.[0];
if (worstRule) {
  const perFile = filesByRule.get(worstRule);
  if (perFile && perFile.size > 0) {
    console.log(`\n  Top files for ${worstRule}:`);
    for (const [file, count] of [...perFile.entries()].sort((a, b) => b[1] - a[1]).slice(0, TOP_FILES)) {
      console.log(`  ${String(count).padStart(7)}  ${file}`);
    }
  }
}

// ── Gate ──────────────────────────────────────────────────────────────────────
if (UPDATE_BASELINE) {
  writeBaseline();
  console.log(`\nlint-app: baseline updated → ${BASELINE_PATH}`);
  process.exit(errorCount > 0 ? 1 : 0);
}

if (errorCount > 0) {
  console.log(`\nlint-app: FAILED — ${errorCount} error(s). Run \`npm run lint:app:raw\` for details.`);
  process.exit(1);
}

if (!baseline) {
  writeBaseline();
  console.log("\nlint-app: no baseline yet — seeded scripts/lint-baseline.json with the current counts.");
  console.log("lint-app: commit that file so this check can start failing on regressions.");
  process.exit(0);
}

const regressions = ordered.filter(([rule, count]) => {
  const accepted = baseline[rule] ?? 0;
  return count > accepted;
});

if (regressions.length > 0) {
  console.log("\nlint-app: FAILED — these rules exceeded their accepted count:");
  for (const [rule, count] of regressions) {
    console.log(`  ${rule}: ${count} > ${baseline[rule] ?? 0}`);
  }
  console.log(
    "\nFix the new findings. Only run `npm run lint:app:baseline` when the total goes DOWN."
  );
  process.exit(1);
}

const improvements = ordered.filter(([rule, count]) => count < (baseline[rule] ?? 0));
if (improvements.length > 0) {
  console.log(
    `\nlint-app: ${improvements.length} rule(s) below baseline — run \`npm run lint:app:baseline\` to lock the gain in.`
  );
}

console.log("\nlint-app: no regressions");
process.exit(0);
