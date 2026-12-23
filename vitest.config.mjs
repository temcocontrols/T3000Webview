import { defineConfig } from "vitest/config";
import vue from "@vitejs/plugin-vue";
import { quasar, transformAssetUrls } from "@quasar/vite-plugin";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "url";

// https://vitejs.dev/config/
export default defineConfig({
  test: {
    environment: "happy-dom",
    setupFiles: "test/vitest/setup-file.js",
    include: [
      // Matches vitest tests in any subfolder of 'src' or into 'test/vitest/__tests__'
      // Matches all files with extension 'js', 'jsx', 'ts' and 'tsx'
      "src/**/*.vitest.{test,spec}.{js,mjs,cjs,ts,mts,cts,jsx,tsx}",
      "test/vitest/__tests__/**/*.{test,spec}.{js,mjs,cjs,ts,mts,cts,jsx,tsx}",
    ],
  },
  // Watch mode (`npm run test:unit`) walks the project root. Visual Studio keeps
  // open handles in .vs/, which makes the watcher throw EBUSY: resource busy or
  // locked. The Rust build output and the vendored C++ tree are equally pointless
  // to crawl, so skip them too.
  server: {
    watch: {
      ignored: [
        "**/.vs/**",
        "**/.git/**",
        "**/node_modules/**",
        "**/target/**",
        "**/T3000-Source/**",
        "**/dist/**",
      ],
    },
  },
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
      // Added for the Designer tests, which import app modules that use the project aliases.
      "@t3-react": fileURLToPath(new URL("./src/t3-react", import.meta.url)),
      "@t3-vue": fileURLToPath(new URL("./src/t3-vue", import.meta.url)),
      "@t3-shared": fileURLToPath(new URL("./src/shared", import.meta.url)),
      "@t3-mobile": fileURLToPath(new URL("./src/t3-mobile", import.meta.url)),
      // Layer aliases - keep in sync with quasar.config.js and tsconfig.json.
      // Rule: one alias per layer (@t3-react/<layer>/...); the per-layer shortcuts
      // '@app', '@layout', '@store', '@features', '@theme' and '@react-shared'
      // are retired.
      // '@legacy-hvac' must stay before the broader '@legacy' entry.
      "@hvac": fileURLToPath(new URL("./src/lib/t3-hvac", import.meta.url)),
      "@legacy-hvac": fileURLToPath(new URL("./src/lib/vue/T3000/Hvac", import.meta.url)),
      "@legacy": fileURLToPath(new URL("./src/lib/vue", import.meta.url)),
      "@eez-bridge": fileURLToPath(new URL("./src/t3-eez-bridge", import.meta.url)),
      "@eez": fileURLToPath(new URL("./src/lib/eez-studio", import.meta.url)),
      // EEZ's own import prefixes (see tsconfig `paths` / quasar.config.js), used by the
      // build-layer modules the Design Hub services pull in.
      "project-editor": fileURLToPath(new URL("./src/lib/eez-studio/project-editor", import.meta.url)),
      "main/settings": fileURLToPath(new URL("./src/lib/eez-studio/main/settings.ts", import.meta.url)),
      "sha256": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/sha256.ts", import.meta.url)),
      "eez-studio-shared/util-electron": fileURLToPath(new URL("./src/lib/eez-studio/eez-studio-shared/util-web.ts", import.meta.url)),
      "eez-studio-shared": fileURLToPath(new URL("./src/lib/eez-studio/eez-studio-shared", import.meta.url)),
      "eez-studio-ui": fileURLToPath(new URL("./src/lib/eez-studio/eez-studio-ui", import.meta.url)),
      "eez-studio-types": fileURLToPath(new URL("./src/lib/eez-studio/eez-studio-types", import.meta.url)),
      "home": fileURLToPath(new URL("./src/lib/eez-studio/home", import.meta.url)),
      "instrument": fileURLToPath(new URL("./src/lib/eez-studio/instrument", import.meta.url)),
      "notebook": fileURLToPath(new URL("./src/lib/eez-studio/notebook", import.meta.url)),
      "shortcuts": fileURLToPath(new URL("./src/lib/eez-studio/shortcuts", import.meta.url)),
      "db-services": fileURLToPath(new URL("./src/lib/eez-studio/db-services", import.meta.url)),
      "pdf-services": fileURLToPath(new URL("./src/lib/eez-studio/pdf-services", import.meta.url)),
      "electron": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/electron-kitchen.ts", import.meta.url)),
      "@electron/remote": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/electron-kitchen.ts", import.meta.url)),
      "better-sqlite3": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/better-sqlite3.ts", import.meta.url)),
      "serialport": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/serialport.ts", import.meta.url)),
      "mousetrap": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/mousetrap.ts", import.meta.url)),
      "simple-git": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/simple-git.ts", import.meta.url)),
      "archiver": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/archiver.ts", import.meta.url)),
      "chokidar": fileURLToPath(new URL("./src/t3-eez-bridge/stubs/chokidar.ts", import.meta.url)),
      "@db": fileURLToPath(new URL("./src/lib/t3-database", import.meta.url)),
      "@transport": fileURLToPath(new URL("./src/lib/t3-transport", import.meta.url)),
      "@t3-types": fileURLToPath(new URL("./src/lib/react/types", import.meta.url)),
      "@lib": fileURLToPath(new URL("./src/lib", import.meta.url)),
    },
  },
  plugins: [
    {
      name: "eez-studio-version-json",
      enforce: "pre",
      transform(code, id) {
        const norm = id.replace(/\\/g, "/");
        const original = code;
        if (norm.endsWith("eez-studio-shared/util-web.ts")) {
          code = code.replaceAll('"/userData"', '"/tmp/eez-userdata"');
        }
        if (norm.endsWith("eez-studio-shared/util-electron.ts")) {
          return readFileSync(
            fileURLToPath(
              new URL(
                "./src/lib/eez-studio/eez-studio-shared/util-web.ts",
                import.meta.url
              )
            ),
            "utf8"
          ).replaceAll('"/userData"', '"/tmp/eez-userdata"');
        }
        if (
          code.includes('require("electron")') ||
          code.includes("require('electron')") ||
          code.includes('require("@electron/remote")') ||
          code.includes("require('@electron/remote')")
        ) {
          code = code
            .replaceAll('require("electron")', "globalThis.__electronStub")
            .replaceAll("require('electron')", "globalThis.__electronStub")
            .replaceAll('require("@electron/remote")', "globalThis.__electronStub")
            .replaceAll("require('@electron/remote')", "globalThis.__electronStub");
        }
        if (norm.endsWith("eez-studio-shared/util.ts")) {
          return code.replace(
            'require("../../package.json").version',
            JSON.stringify(
              JSON.parse(
                readFileSync(
                  fileURLToPath(new URL("./package.json", import.meta.url)),
                  "utf8"
                )
              ).version
            )
          );
        }
        return code === original ? null : code;
      },
    },
    vue({
      template: { transformAssetUrls },
    }),
    quasar({
      sassVariables: "src/quasar-variables.scss",
    }),
    // The designer bundle leaves require("decompress") as a bare call, and the
    // browser polyfill supplies it. Point that one call at the same polyfill
    // so the test does not unpack with Node's decompress package instead.
    {
      name: "webview-dashboard-decompress",
      transform(code, id) {
        if (!id.includes("open-projects-manager.ts") && !id.includes("debug-info-runtime.ts")) {
          return;
        }
        return code.replace(
          /require\((["'])decompress\1\)/g,
          "globalThis.require($1decompress$1)"
        );
      },
    },
  ],
});
