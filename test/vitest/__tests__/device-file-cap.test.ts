/**
 * Per-file cap: one staged body may not exceed the device's `max_file`
 * (262,144 B measured; 263,168 B answers 413 `file_too_large`).
 *
 * The regression this guards against is N5/N12 from the deploy test plan: a PNG
 * that is fine as bytes but too large once base64-encoded was accepted by
 * `images/push`, reported as deployed, and then never drawn on the panel.
 */
import { describe, expect, it } from "vitest";

import {
    describeOversizedFiles,
    findOversizedFiles
} from "../../../src/lib/eez-studio/project-editor/build/device-rest-client";

const MAX = 256 * 1024;

const file = (path: string, bytes: number) => ({ path, body: "x".repeat(bytes) });

describe("findOversizedFiles", () => {
    it("returns nothing when every file fits", () => {
        const files = [file("images/small", MAX), file("screens/time", 5000)];
        expect(findOversizedFiles(files, MAX)).toEqual([]);
    });

    it("names the files that are over the cap, with their sizes", () => {
        const files = [file("images/big", MAX + 1), file("images/ok", 100), file("screens/big", MAX * 2)];
        expect(findOversizedFiles(files, MAX)).toEqual([
            { path: "images/big", bytes: MAX + 1 },
            { path: "screens/big", bytes: MAX * 2 }
        ]);
    });

    it("checks nothing when the device did not report a limit", () => {
        expect(findOversizedFiles([file("images/big", MAX * 4)], 0)).toEqual([]);
    });
});

describe("describeOversizedFiles", () => {
    it("names every file, the limit and the fix", () => {
        const message = describeOversizedFiles(
            [{ path: "images/ScreenShot", bytes: 480816 }],
            MAX
        );
        expect(message).toContain("images/ScreenShot");
        expect(message).toContain("470 KB");
        expect(message).toContain("256 KB");
        expect(message).toContain("Re-encode the PNG");
    });

    it("uses the singular when only one file is too large", () => {
        expect(describeOversizedFiles([{ path: "images/x", bytes: MAX + 1 }], MAX)).toMatch(
            /^1 file exceeds/
        );
    });
});
