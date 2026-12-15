import { installQuasarPlugin } from "@quasar/quasar-app-extension-testing-unit-vitest";
import * as electronStub from "../../src/t3-eez-bridge/stubs/electron-kitchen.ts";

installQuasarPlugin();
globalThis.__electronStub = electronStub;

// The browser stub's BrowserWindow has no webContents.getURL. Service lookup
// only needs to know this is not the hidden service window.
const OriginalBrowserWindow = electronStub.BrowserWindow;
electronStub.BrowserWindow.getAllWindows = () => {
    const win = new OriginalBrowserWindow();
    win.webContents.getURL = () => "http://localhost/";
    return [win];
};
