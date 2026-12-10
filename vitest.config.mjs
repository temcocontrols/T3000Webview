import { defineConfig } from "vitest/config";
import vue from "@vitejs/plugin-vue";
import { quasar, transformAssetUrls } from "@quasar/vite-plugin";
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
      "@db": fileURLToPath(new URL("./src/lib/t3-database", import.meta.url)),
      "@transport": fileURLToPath(new URL("./src/lib/t3-transport", import.meta.url)),
      "@t3-types": fileURLToPath(new URL("./src/lib/react/types", import.meta.url)),
      "@lib": fileURLToPath(new URL("./src/lib", import.meta.url)),
    },
  },
  plugins: [
    vue({
      template: { transformAssetUrls },
    }),
    quasar({
      sassVariables: "src/quasar-variables.scss",
    }),
  ],
});
