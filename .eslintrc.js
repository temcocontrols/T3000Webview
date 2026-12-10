module.exports = {
  // https://eslint.org/docs/user-guide/configuring#configuration-cascading-and-hierarchy
  // This option interrupts the configuration hierarchy at this file
  // Remove this if you have an higher level ESLint config file (it usually happens into a monorepos)
  root: true,

  parserOptions: {
    ecmaVersion: "2021", // Allows for the parsing of modern ECMAScript features
    parser: require.resolve("@typescript-eslint/parser"),
    extraFileExtensions: [".vue"],
  },

  env: {
    node: true,
    browser: true,
    "vue/setup-compiler-macros": true,
  },

  // Rules order is important, please avoid shuffling them
  extends: [
    // Base ESLint recommended rules
    // 'eslint:recommended',

    // https://github.com/typescript-eslint/typescript-eslint/tree/master/packages/eslint-plugin#usage
    // ESLint typescript rules
    // "plugin:@typescript-eslint/recommended",

    // Uncomment any of the lines below to choose desired strictness,
    // but leave only one uncommented!
    // See https://eslint.vuejs.org/rules/#available-rules
    "plugin:vue/vue3-essential", // Priority A: Essential (Error Prevention)
    // 'plugin:vue/vue3-strongly-recommended', // Priority B: Strongly Recommended (Improving Readability)
    // 'plugin:vue/vue3-recommended', // Priority C: Recommended (Minimizing Arbitrary Choices and Cognitive Overhead)

    // https://github.com/prettier/eslint-config-prettier#installation
    // usage with Prettier, provided by 'eslint-config-prettier'.
    "prettier",
  ],

  plugins: [
    // required to apply rules which need type information
    "@typescript-eslint",

    // https://eslint.vuejs.org/user-guide/#why-doesn-t-it-work-on-vue-files
    // required to lint *.vue files
    "vue",

    // https://github.com/typescript-eslint/typescript-eslint/issues/389#issuecomment-509292674
    // Prettier has not been included as plugin to avoid performance impact
    // add it as an extension for your IDE
  ],

  globals: {
    ga: "readonly", // Google Analytics
    cordova: "readonly",
    __statics: "readonly",
    __QUASAR_SSR__: "readonly",
    __QUASAR_SSR_SERVER__: "readonly",
    __QUASAR_SSR_CLIENT__: "readonly",
    __QUASAR_SSR_PWA__: "readonly",
    process: "readonly",
    Capacitor: "readonly",
    chrome: "readonly",
  },

  // add your custom rules here
  rules: {
    "prefer-promise-reject-errors": "off",

    // allow debugger during development only
    "no-debugger": process.env.NODE_ENV === "production" ? "error" : "off",

    // quotes: ["warn", "single", { avoidEscape: true }],

    // this rule, if on, would require explicit return type on the `render` function
    "@typescript-eslint/explicit-function-return-type": "off",

    // in plain CommonJS modules, you can't use `import foo = require('foo')` to pass this rule, so it has to be disabled
    "@typescript-eslint/no-var-requires": "off",

    // The core 'no-unused-vars' rules (in the eslint:recommended ruleset)
    // does not work with type definitions
    "no-unused-vars": "off",
  },

  overrides: [
    // ── TypeScript ─────────────────────────────────────────────────────────
    // This block is the reason eslint "sees" the React code at all. Without
    // `plugin:@typescript-eslint/recommended` the only rules that ever reached
    // a .tsx file were the two console/debugger overrides further down, so
    // `any`, unused bindings and bad imports went unreported across ~113k
    // lines. `recommended` is not type-aware (no parserOptions.project), so it
    // stays fast enough for a pre-commit run.
    {
      files: ["*.ts", "*.tsx"],
      parser: "@typescript-eslint/parser",
      extends: ["plugin:@typescript-eslint/recommended"],
      rules: {
        // Downgraded to warn: legitimate uses exist and the existing backlog is
        // large. `npm run lint` stays green; the counts remain visible.
        "@typescript-eslint/no-explicit-any": "warn",
        "@typescript-eslint/no-unused-vars": [
          "warn",
          { argsIgnorePattern: "^_", varsIgnorePattern: "^_", caughtErrors: "none" },
        ],
        "@typescript-eslint/no-require-imports": "warn",
        "@typescript-eslint/ban-ts-comment": "warn",
        "@typescript-eslint/no-empty-object-type": "warn",

        // These catch real defects (unsafe call sites, wrapper objects,
        // duplicate enum values) and cost nothing to satisfy in new code.
        "@typescript-eslint/no-unsafe-function-type": "error",
        "@typescript-eslint/no-wrapper-object-types": "error",
      },
    },

    // App code only (src/lib/* is vendored EEZ/HVAC and keeps its own logging).
    // A raw console call is invisible in production — terser `drop_console` in
    // quasar.config.js removes the whole `console` object — so logs must go
    // through LogUtil / shared/core/logging/logger.ts, which also writes the
    // T3_Webview_*.log files.
    {
      files: [
        "src/t3-react/**/*.ts",
        "src/t3-react/**/*.tsx",
        "src/t3-mobile/**/*.ts",
        "src/t3-mobile/**/*.tsx",
        "src/shared/**/*.ts",
        "src/shared/**/*.tsx",
        "src/t3-vue/**/*.ts",
        "src/t3-vue/**/*.tsx",
      ],
      rules: {
        "no-console": ["error", { allow: ["warn", "error"] }],
        "no-debugger": "error",
      },
    },

    // The layer boundary, enforced. The two HVAC engines are separate forks:
    // React/mobile code must reach the new engine through @hvac (and its shared
    // modules through @t3-shared / @t3-types), never through the legacy Vue tree.
    // Without this rule a single wrong import silently re-couples the two
    // engines and ships the other engine's code into the React chunks.
    {
      files: [
        "src/t3-react/**/*.ts",
        "src/t3-react/**/*.tsx",
        "src/t3-mobile/**/*.ts",
        "src/t3-mobile/**/*.tsx",
      ],
      rules: {
        "no-restricted-imports": [
          "error",
          {
            patterns: [
              {
                group: ["@legacy", "@legacy/*", "@legacy-hvac", "@legacy-hvac/*", "@/lib/vue/*", "@common/*", "@shared/*"],
                message:
                  "React/mobile code must not import the legacy Vue engine. Use @hvac, @t3-shared or @t3-types instead.",
              },
            ],
          },
        ],
      },
    },
  ],
};
