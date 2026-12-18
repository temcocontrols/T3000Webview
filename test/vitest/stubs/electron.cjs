/** Node resolver stand-in so util-electron.ts can load under Vitest. */
const noop = () => {};

const app = {
    getPath: () => "/tmp",
    getVersion: () => "0.0.0",
    relaunch: noop,
    exit: noop,
    whenReady: () => Promise.resolve(),
    on: noop,
    getName: () => "EEZ Studio",
    getAppPath: () => "/",
    isPackaged: false,
    commandLine: { appendSwitch: noop },
    getLocale: () => "en"
};

class MenuItem {}
class Menu {}
class BrowserWindow {
    static getAllWindows() {
        return [];
    }
    static fromId() {
        return { webContents: { send: noop, on: noop, isCrashed: () => false } };
    }
}

function getCurrentWindow() {
    return {
        id: 1,
        webContents: { send: noop, on: noop },
        close: noop,
        focus: noop,
        isDestroyed: () => false
    };
}

const ipcRenderer = {
    on: noop,
    once: noop,
    send: noop,
    sendSync: () => [],
    invoke: () => Promise.resolve(),
    removeListener: noop,
    removeAllListeners: noop
};

module.exports = {
    app,
    MenuItem,
    Menu,
    BrowserWindow,
    getCurrentWindow,
    ipcRenderer,
    ipcMain: { on: noop, handle: noop, once: noop },
    dialog: {
        showOpenDialog: () => Promise.resolve({ canceled: true, filePaths: [] }),
        showSaveDialog: () => Promise.resolve({ canceled: true }),
        showMessageBox: () => Promise.resolve({ response: 0 })
    },
    shell: { openExternal: noop, openPath: () => Promise.resolve("") },
    clipboard: { writeText: noop },
    nativeImage: { createFromPath: () => ({}) }
};
