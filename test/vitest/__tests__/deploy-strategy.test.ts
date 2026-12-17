/**
 * Deploy routing: a minimal change must not re-upload the whole screen set.
 *
 * The regression this guards against is real and was reported from the field:
 * editing one widget through the WebView pushed all 15 screens and 22 images
 * (37 files, both flash slots rewritten) because a modification-only deploy was
 * routed through the all-or-nothing transaction.
 */
import { describe, expect, it } from "vitest";

import {
    chooseDeployStrategy,
    commitCountsMismatch,
    isBaselineStale,
    type DeployDiffCounts
} from "../../../src/lib/eez-studio/project-editor/build/deploy-strategy";

const base: DeployDiffCounts = {
    baselineSource: "manifest",
    changedScreens: 0,
    changedImages: 0,
    removedScreens: 0,
    removedImages: 0
};

const diff = (over: Partial<DeployDiffCounts>): DeployDiffCounts => ({ ...base, ...over });

describe("deploy strategy", () => {
    it("does nothing when the device already matches the project", () => {
        expect(chooseDeployStrategy(diff({}))).toBe("none");
    });

    it("pushes only the changed screen for a one-screen edit", () => {
        expect(chooseDeployStrategy(diff({ changedScreens: 1 }))).toBe("incremental");
    });

    it("pushes only the changed images for an image-only edit", () => {
        expect(chooseDeployStrategy(diff({ changedImages: 2 }))).toBe("incremental");
    });

    it("stays incremental when screens and images both changed", () => {
        expect(chooseDeployStrategy(diff({ changedScreens: 2, changedImages: 3 }))).toBe(
            "incremental"
        );
    });

    it("uses the full deploy when a screen was deleted", () => {
        // A per-file PUT cannot remove a file, so the set has to be rebuilt.
        expect(chooseDeployStrategy(diff({ removedScreens: 1 }))).toBe("full");
    });

    it("uses the full deploy when an image was deleted", () => {
        expect(chooseDeployStrategy(diff({ removedImages: 1 }))).toBe("full");
    });

    it("uses the full deploy when nothing can be diffed against", () => {
        // Brand-new project, factory-reset panel, or a manifest from an older
        // hash scheme: the device may hold assets the project does not know.
        expect(chooseDeployStrategy(diff({ baselineSource: null, changedScreens: 15 }))).toBe(
            "full"
        );
    });

    it("treats a removal as a change even when the device has no baseline", () => {
        expect(
            chooseDeployStrategy(
                diff({ baselineSource: "device-import", removedScreens: 2 })
            )
        ).toBe("full");
    });

    it("prefers the full deploy when a change and a removal arrive together", () => {
        expect(
            chooseDeployStrategy(diff({ changedScreens: 1, removedScreens: 1 }))
        ).toBe("full");
    });

    it("accepts a baseline that came from device-import rather than a manifest", () => {
        expect(
            chooseDeployStrategy(diff({ baselineSource: "device-import", changedScreens: 1 }))
        ).toBe("incremental");
    });
});

describe("commit counts (TC-169)", () => {
    // The device activates whatever was staged and cannot tell a whole project
    // from a slice of one; the studio owns the set, so a smaller count in the
    // commit reply means a partial set is live.
    it("accepts a reply that reports the whole set", () => {
        expect(commitCountsMismatch({ screens: 15, images: 17 }, { screens: 15, images: 17 })).toBeNull();
    });

    it("reports a partial activation", () => {
        expect(commitCountsMismatch({ screens: 15, images: 17 }, { screens: 1, images: 0 })).toBe(
            "1 of 15 screens, 0 of 17 images"
        );
    });

    it("treats missing counts (older firmware) as unknown, not a mismatch", () => {
        expect(commitCountsMismatch({ screens: 15, images: 17 }, {})).toBeNull();
    });

    it("catches an image-only mismatch", () => {
        expect(commitCountsMismatch({ screens: 15, images: 17 }, { screens: 15, images: 2 })).toBe(
            "2 of 17 images"
        );
    });
});

describe("baseline staleness", () => {
    // A panel drops `revision` to 0 on a factory reset and bumps it on every
    // transactional commit; a per-file PUT leaves it alone. When it no longer
    // matches the manifest, the screens on the panel were changed elsewhere.
    it("detects a panel factory-reset from the device's own page", () => {
        expect(isBaselineStale(7, 0)).toBe(true);
    });

    it("detects another PC's transactional deploy", () => {
        expect(isBaselineStale(7, 8)).toBe(true);
    });

    it("accepts the revision the last deploy recorded", () => {
        expect(isBaselineStale(7, 7)).toBe(false);
    });

    it("cannot tell without a recorded revision (older manifest)", () => {
        expect(isBaselineStale(undefined, 0)).toBe(false);
    });

    it("cannot tell without a device revision (firmware without device/status)", () => {
        expect(isBaselineStale(7, undefined)).toBe(false);
    });

    it("cannot tell when neither side knows", () => {
        expect(isBaselineStale(undefined, undefined)).toBe(false);
    });
});
