/**
 * deploy-strategy.ts — which push mechanism a deploy has to use.
 *
 * The device offers two ways to write a screen set and they are not
 * interchangeable:
 *
 *   - per-file PUT (`screens/<name>`, `images/push`) can add and replace
 *     individual files, but cannot remove one;
 *   - the transactional deploy (`deploy/begin` … `commit`) is all-or-nothing:
 *     `begin` empties the inactive slot and `commit` validates a complete set,
 *     so it always uploads everything.
 *
 * A one-widget edit must go through the per-file route — otherwise a minimal
 * change re-uploads every screen and image and rewrites both flash slots. A
 * deletion or a deploy with no baseline must go through the transaction,
 * because the device's set has to be rebuilt rather than patched.
 *
 * Kept free of imports so the rule can be unit-tested without a device.
 */

export type DeployStrategy = "none" | "incremental" | "full";

export interface DeployDiffCounts {
    /** Where the baseline came from; null when there is nothing to diff against. */
    baselineSource: string | null;
    changedScreens: number;
    changedImages: number;
    removedScreens: number;
    removedImages: number;
}

/**
 * - `none` — the device already matches the project.
 * - `incremental` — push only the changed files.
 * - `full` — rebuild the whole set with one transactional deploy.
 */
export function chooseDeployStrategy(diff: DeployDiffCounts): DeployStrategy {
    const changed = diff.changedScreens + diff.changedImages;
    const removed = diff.removedScreens + diff.removedImages;

    if (changed === 0 && removed === 0) {
        return "none";
    }

    // No baseline: brand-new project, factory-reset panel, or a manifest from an
    // older hash scheme. The device may hold assets the project does not know
    // about, and only a full deploy can get rid of them.
    if (!diff.baselineSource) {
        return "full";
    }

    // A deletion cannot be expressed as a PUT, and patching would leave the
    // removed asset on the panel forever while the manifest forgets it.
    if (removed > 0) {
        return "full";
    }

    return "incremental";
}

/**
 * Is the commit reply describing the set that was staged (TC-169)?
 *
 * The device activates whatever was staged — it cannot tell a whole project from
 * a slice of one — so a smaller count in the reply means a partial set is live.
 * `undefined` (older firmware that does not report counts) is "unknown" and
 * passes; only a reported number that differs is a mismatch.
 *
 * Returns a human description of the mismatch, or null when it matches.
 */
export function commitCountsMismatch(
    expected: { screens: number; images: number },
    actual: { screens?: number; images?: number }
): string | null {
    const parts: string[] = [];
    if (typeof actual.screens === "number" && actual.screens !== expected.screens) {
        parts.push(`${actual.screens} of ${expected.screens} screens`);
    }
    if (typeof actual.images === "number" && actual.images !== expected.images) {
        parts.push(`${actual.images} of ${expected.images} images`);
    }
    return parts.length > 0 ? parts.join(", ") : null;
}

/**
 * Is the recorded baseline still describing the panel?
 *
 * Change detection is local (project vs manifest), so it cannot see a panel
 * whose screen set changed through some other route: a factory reset from the
 * device's own page, a firmware re-flash that re-seeds the embedded screens, or
 * another PC deploying the same panel. The panel is the only witness — it drops
 * `revision` to 0 on a factory reset and bumps it on every transactional
 * commit, while a per-file PUT leaves it alone.
 *
 * A mismatch therefore means "the baseline no longer describes this device" and
 * the caller must rebuild the full set; keeping it would report every screen as
 * unchanged and leave the panel on content this project never deployed.
 *
 * Unknown on either side (older manifest without `revision`, firmware without
 * `device/status`) is "cannot tell": keep trusting the baseline rather than
 * forcing a full push on every deploy.
 */
export function isBaselineStale(
    manifestRevision: number | undefined,
    deviceRevision: number | undefined
): boolean {
    return (
        typeof manifestRevision === "number" &&
        typeof deviceRevision === "number" &&
        manifestRevision !== deviceRevision
    );
}
