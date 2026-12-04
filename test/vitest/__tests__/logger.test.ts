/**
 * The front end's single logging entry point (`shared/core/logging/logger.ts`).
 *
 * Two behaviours here were wrong before the two modules were merged and are the
 * reason a field log line could be useless:
 *
 *  - `LogUtil.Error('Device fetch error:', err)` sent the `Error` object itself,
 *    and `JSON.stringify(new Error())` is `{}` — the line reached
 *    `T3_Webview_*.log` with no error text and no stack.
 *  - every call fired its own POST immediately, so a chatty call site (settings
 *    refresh logs whole responses) put all of its requests on the wire at once
 *    and out of order.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { logFrontendEvent } from "../../../src/shared/core/logging/logger";

type Sent = { url: string; body: any };

let sent: Sent[] = [];
let fetchMock: ReturnType<typeof vi.fn>;

beforeEach(() => {
    sent = [];
    fetchMock = vi.fn(async (url: string, init: any) => {
        sent.push({ url: String(url), body: JSON.parse(init.body) });
        return { ok: true } as any;
    });
    vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
    vi.unstubAllGlobals();
});

describe("logFrontendEvent", () => {
    it("posts the event to the API log endpoint", async () => {
        await logFrontendEvent({ level: "error", category: "DEVICE", message: "boom" });
        expect(fetchMock).toHaveBeenCalledTimes(1);
        expect(sent[0].url).toMatch(/\/api\/log$/);
        expect(sent[0].body).toMatchObject({ level: "error", category: "DEVICE", message: "boom" });
        expect(typeof sent[0].body.timestamp).toBe("string");
    });

    it("serializes an Error param so the log line keeps its text and stack", async () => {
        const err = new Error("device did not answer");
        err.name = "DeviceError";
        await logFrontendEvent({ level: "error", category: "DEVICE", message: "fetch failed", params: [err] });

        const [param] = sent[0].body.params;
        expect(param.name).toBe("DeviceError");
        expect(param.message).toBe("device did not answer");
        expect(param.stack).toContain("device did not answer");

        // The value on the wire is no longer the empty object JSON.stringify makes of an Error.
        expect(sent[0].body.params).not.toEqual([{}]);
    });

    it("keeps a nested cause", async () => {
        const err = new Error("outer", { cause: new Error("inner") });
        await logFrontendEvent({ level: "error", category: "DEVICE", message: "x", params: [err] });
        expect(sent[0].body.params[0].cause.message).toBe("inner");
    });

    it("caps very long strings", async () => {
        await logFrontendEvent({
            level: "debug",
            category: "API_REQ",
            message: "response",
            params: ["x".repeat(5000)],
        });
        const [param] = sent[0].body.params;
        expect(param.length).toBeLessThan(2100);
        expect(param).toMatch(/\(5000 chars\)$/);
    });

    it("sends in call order, one request at a time", async () => {
        let inFlight = 0;
        let maxInFlight = 0;
        fetchMock.mockImplementation(async (url: string, init: any) => {
            inFlight++;
            maxInFlight = Math.max(maxInFlight, inFlight);
            await new Promise((resolve) => setTimeout(resolve, 5));
            sent.push({ url: String(url), body: JSON.parse(init.body) });
            inFlight--;
            return { ok: true } as any;
        });

        await Promise.all(
            ["one", "two", "three"].map((message) =>
                logFrontendEvent({ level: "info", category: "DEVICE", message })
            )
        );

        expect(sent.map((s) => s.body.message)).toEqual(["one", "two", "three"]);
        expect(maxInFlight).toBe(1);
    });

    it("does not break the queue when a request fails", async () => {
        fetchMock.mockImplementationOnce(async () => {
            throw new Error("api down");
        });
        await logFrontendEvent({ level: "info", category: "DEVICE", message: "first" });
        await logFrontendEvent({ level: "info", category: "DEVICE", message: "second" });

        expect(fetchMock).toHaveBeenCalledTimes(2);
        expect(sent.map((s) => s.body.message)).toEqual(["second"]);
    });
});
