/**
 * Deploy baseline seeded at import ("Load from device", step 6).
 *
 * The manifest written by the import must be one the deploy TRUSTS, otherwise a
 * freshly imported project falls back to "no baseline" and the first deploy
 * re-uploads every screen — the exact complaint this baseline exists to fix.
 */
import { describe, expect, it } from "vitest";

import {
    MANIFEST_HASH_VERSION,
    buildDeployManifest,
    canonicalSignature,
    contentSignature
} from "../../../src/lib/t3-eez-studio/project-editor/build/deploy-manifest";

const screens = {
    main_menu: { bg_color: "#000000", widgets: { Screen: { type: "Widget" } } },
    home_screen: { bg_color: "#101010", widgets: { Screen: { type: "Widget" } } }
};

const images = [{ name: "logo", width: 40, height: 20, data_base64: "AAAA" }];

describe("deploy manifest", () => {
    it("carries the hash version the deploy trusts", () => {
        const manifest = buildDeployManifest({ screens, images });
        expect(manifest.hashVersion).toBe(MANIFEST_HASH_VERSION);
    });

    it("hashes a screen the same way the deploy does", () => {
        const manifest = buildDeployManifest({ screens, images });
        expect(manifest.screenHashes.main_menu).toBe(
            canonicalSignature(screens.main_menu)
        );
        expect(manifest.imageHashes.logo).toBe(contentSignature("AAAA"));
    });

    it("agrees with a re-export whose keys arrived in a different order", () => {
        const reordered = {
            main_menu: { widgets: { Screen: { type: "Widget" } }, bg_color: "#000000" }
        };
        expect(buildDeployManifest({ screens: reordered, images }).screenHashes.main_menu).toBe(
            buildDeployManifest({ screens, images }).screenHashes.main_menu
        );
    });

    it("lists exactly the screens and images that were hashed", () => {
        const manifest = buildDeployManifest({ screens, images });
        expect(manifest.screens.sort()).toEqual(["home_screen", "main_menu"]);
        expect(manifest.screenCount).toBe(2);
        expect(manifest.imageCount).toBe(1);
        expect(manifest.images).toEqual([
            { name: "logo", width: 40, height: 20, color_format: undefined }
        ]);
    });

    it("records the panel revision so the next deploy can tell it was reset", () => {
        expect(buildDeployManifest({ screens, images, revision: 7 }).revision).toBe(7);
        expect(buildDeployManifest({ screens, images }).revision).toBeUndefined();
    });
});
