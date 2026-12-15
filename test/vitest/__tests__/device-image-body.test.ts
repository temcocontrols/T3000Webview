/**
 * Image payload shape: neither `images/push` nor the staging PUT decodes
 * `data_base64`, so a body that is not base64 is stored with **200** and then
 * drawn as nothing — the deploy reports success and the panel shows a gap.
 *
 * The regression this guards against is N13 from the deploy test plan
 * (TC-007 / TC-166): `{"name":"probe","data_base64":"!!!!"}` answers 200 on the
 * device. `checkDeviceCompatibility` reports it before a deploy starts; these
 * checks are the transport's own, so a caller that skips compat is covered too.
 */
import { describe, expect, it } from "vitest";

import {
    describeInvalidImageBodies,
    findInvalidImageBodies
} from "../../../src/lib/eez-studio/project-editor/build/device-rest-client";

/** A 1x1 PNG, base64 — the shape the device expects. */
const PNG =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

const img = (name: string, data_base64: unknown) => ({ name, data_base64 });

describe("findInvalidImageBodies", () => {
    it("accepts a real base64 PNG", () => {
        expect(findInvalidImageBodies([img("probe", PNG)])).toEqual([]);
    });

    it("rejects a payload that is not base64 at all", () => {
        expect(findInvalidImageBodies([img("probe", "!!!!")])).toEqual([
            { name: "probe", reason: "chars" },
        ]);
    });

    it("rejects a truncated payload before it looks at the characters", () => {
        expect(findInvalidImageBodies([img("probe", PNG.slice(0, 51))])).toEqual([
            { name: "probe", reason: "length" },
        ]);
    });

    it("accepts padding, and applies the length rule to long payloads", () => {
        expect(findInvalidImageBodies([img("a", "AAAA")])).toEqual([]);
        expect(findInvalidImageBodies([img("a", "AAAAAA==")])).toEqual([]);
        expect(findInvalidImageBodies([img("a", "A".repeat(8192))])).toEqual([]);
        expect(findInvalidImageBodies([img("a", "A".repeat(8192) + "!")])).toEqual([
            { name: "a", reason: "length" },
        ]);
        // Characters are only inspected in the first 4096: the same rule the
        // compat check applies, so a body cannot pass one gate and fail the other.
        expect(findInvalidImageBodies([img("a", "!!!!" + "A".repeat(8192))])).toEqual([
            { name: "a", reason: "chars" },
        ]);
        expect(findInvalidImageBodies([img("a", "A".repeat(8192) + "!")])).toHaveLength(1);
    });

    it("names every bad image, and skips ones with no payload", () => {
        const found = findInvalidImageBodies([
            img("good", PNG),
            img("bad1", "!!!!"),
            img("bad2", "AAA"),
            img("empty", ""),
            img("missing", undefined),
            { name: "  " },
        ]);
        expect(found).toEqual([
            { name: "bad1", reason: "chars" },
            { name: "bad2", reason: "length" },
        ]);
    });
});

describe("describeInvalidImageBodies", () => {
    it("names the image, the reason and the fix", () => {
        const one = describeInvalidImageBodies([{ name: "probe", reason: "chars" }]);
        expect(one).toContain('"probe"');
        expect(one).toContain("not base64");
        expect(one).toContain("draw nothing");
        expect(one).toContain("Re-add the PNG");
        expect(one).toContain("1 image is");
    });

    it("counts several images and states each reason", () => {
        const many = describeInvalidImageBodies([
            { name: "a", reason: "length" },
            { name: "b", reason: "chars" },
        ]);
        expect(many).toContain("2 images are");
        expect(many).toContain('"a" (length is not a multiple of 4)');
        expect(many).toContain('"b" (not base64)');
    });
});
