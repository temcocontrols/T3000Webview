#!/usr/bin/env node
/**
 * compare-device-json.mjs — is the deploy output still what the panel served?
 *
 *   node scripts/compare-device-json.mjs <truth-dir> <candidate-dir>
 *
 * Typical use after "Load from device" + "Deploy to Device" with no edits:
 *
 *   node scripts/compare-device-json.mjs \
 *       ../T3-programmable-controller-on-ESP32/components/temco_dynamic_display/DefaultScreens \
 *       "<T3000>/ResourceFile/webview/t3web/t3-eez/project/<name>/device-export"
 *
 * Comparison is canonical (object keys sorted) and does NOT depend on file
 * formatting. Two widgets are matched by their NAME CHAIN
 * (HomeScreen/TemperatureContainer/TemperatureVal), not by tree position, so a
 * re-parented widget shows up as added+removed instead of a wall of property
 * noise. Property differences are reported per property name.
 *
 * Exit code: 0 when every screen matches, 1 otherwise (CI-friendly).
 */
import fs from "fs";
import path from "path";

const SKIP = new Set(["deploy-manifest.json", "native-state.json"]);

const [truthDir, candidateDir] = process.argv.slice(2);
if (!truthDir || !candidateDir) {
    console.error("usage: node scripts/compare-device-json.mjs <truth-dir> <candidate-dir>");
    process.exit(2);
}

const readDir = (dir) => {
    if (!fs.existsSync(dir)) {
        console.error(`missing directory: ${dir}`);
        process.exit(2);
    }
    return fs
        .readdirSync(dir)
        .filter((f) => f.endsWith(".json") && !SKIP.has(f))
        .map((f) => f.replace(/\.json$/, ""))
        .sort();
};

const canonicalize = (v) => {
    if (Array.isArray(v)) return v.map(canonicalize);
    if (v && typeof v === "object") {
        const out = {};
        for (const k of Object.keys(v).sort()) out[k] = canonicalize(v[k]);
        return out;
    }
    return v;
};

const propsOf = (w) => {
    const out = {};
    for (const k of Object.keys(w || {})) if (k !== "children") out[k] = w[k];
    return out;
};

/** Map "Root/Child/Leaf" → widget properties (no children). */
const indexWidgets = (screen) => {
    const map = new Map();
    const walk = (widget, chain) => {
        for (const [name, child] of Object.entries(widget.children || {})) {
            const p = chain ? `${chain}/${name}` : name;
            map.set(p, propsOf(child));
            walk(child, p);
        }
    };
    for (const [rootName, root] of Object.entries(screen.widgets || {})) {
        map.set(rootName, propsOf(root));
        walk(root, rootName);
    }
    return map;
};

const truthNames = readDir(truthDir);
const candidateNames = readDir(candidateDir);

let failures = 0;
const onlyTruth = truthNames.filter((n) => !candidateNames.includes(n));
const onlyCandidate = candidateNames.filter((n) => !truthNames.includes(n));
if (onlyTruth.length) {
    console.log(`missing in candidate: ${onlyTruth.join(", ")}`);
    failures += onlyTruth.length;
}
if (onlyCandidate.length) {
    console.log(`extra in candidate: ${onlyCandidate.join(", ")}`);
    failures += onlyCandidate.length;
}

const propertyCounts = new Map();
const examples = [];
console.log(`\n${"screen".padEnd(26)} verdict        widgets        props  fonts  bitmaps  root`);

for (const name of truthNames) {
    const candidatePath = path.join(candidateDir, `${name}.json`);
    if (!fs.existsSync(candidatePath)) continue;
    const truth = JSON.parse(fs.readFileSync(path.join(truthDir, `${name}.json`), "utf8"));
    const candidate = JSON.parse(fs.readFileSync(candidatePath, "utf8"));

    const identical =
        JSON.stringify(canonicalize(truth)) === JSON.stringify(canonicalize(candidate));

    const a = indexWidgets(truth);
    const b = indexWidgets(candidate);
    const onlyA = [...a.keys()].filter((k) => !b.has(k));
    const onlyB = [...b.keys()].filter((k) => !a.has(k));

    let propDiffs = 0;
    for (const key of a.keys()) {
        if (!b.has(key)) continue;
        const pa = a.get(key);
        const pb = b.get(key);
        for (const field of new Set([...Object.keys(pa), ...Object.keys(pb)])) {
            const va = JSON.stringify(pa[field]);
            const vb = JSON.stringify(pb[field]);
            if (va === vb) continue;
            propDiffs++;
            propertyCounts.set(field, (propertyCounts.get(field) || 0) + 1);
            if (examples.length < 12 && !field.startsWith("events")) {
                examples.push(`${name} ${key} .${field}: ${va} -> ${vb}`);
            }
        }
    }

    const sortTable = (t) => JSON.stringify([...(t || [])].sort());
    const fontsOk = sortTable(truth.fonts) === sortTable(candidate.fonts);
    const bitmapsOk = sortTable(truth.bitmaps) === sortTable(candidate.bitmaps);
    const rootA = Object.keys(truth.widgets || {})[0];
    const rootB = Object.keys(candidate.widgets || {})[0];

    if (!identical || onlyA.length || onlyB.length) failures++;
    console.log(
        name.padEnd(26) +
            (identical ? "IDENTICAL   " : "different   ").padEnd(15) +
            `${-onlyA.length}/+${onlyB.length}`.padEnd(15) +
            String(propDiffs).padEnd(7) +
            (fontsOk ? "OK" : "DIFF").padEnd(7) +
            (bitmapsOk ? "OK" : "DIFF").padEnd(9) +
            (rootA === rootB ? "OK" : `${rootA}->${rootB}`)
    );
}

if (propertyCounts.size) {
    console.log("\nproperty differences:");
    [...propertyCounts.entries()]
        .sort((x, y) => y[1] - x[1])
        .slice(0, 25)
        .forEach(([k, c]) => console.log(`  ${String(c).padStart(4)}x ${k}`));
}
if (examples.length) {
    console.log("\nexamples:");
    examples.forEach((e) => console.log(`  ${e}`));
}

console.log(
    failures === 0
        ? `\nOK — ${truthNames.length} screens match ${path.basename(candidateDir)}`
        : `\nFAILED — ${failures} screen(s) differ`
);
process.exit(failures === 0 ? 0 : 1);
