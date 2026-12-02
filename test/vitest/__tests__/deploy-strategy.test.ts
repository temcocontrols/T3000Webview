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
    type DeployDiffCounts
} from "../../../src/lib/t3-eez-studio/project-editor/build/deploy-strategy";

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
