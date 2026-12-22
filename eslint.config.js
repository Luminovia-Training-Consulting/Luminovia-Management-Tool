/** ESLint boundaries for browser code, Node tools and shared configuration. */
import js from "@eslint/js";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config(
    {
        // Pinned upstream source and generated/private files are excluded from local JS lint rules.
        ignores: [
            "dist",
            "frontend/.theme",
            "frontend/.nuxt",
            "frontend/.nuxt-*",
            "frontend/.output",
            "frontend/dist",
            "frontend/node_modules",
            "frontend/test-results",
            "frontend/playwright-report",
            "deploy/lms-content/h5p/dist",
            // Tests replace this generated report tree; it contains no maintained source.
            "coverage",
            ".local",
            "node_modules",
            "deploy/hostinger/supabase/upstream",
            "playwright-report",
            "test-results",
        ],
    },
    js.configs.recommended,
    ...tseslint.configs.recommended,
    {
        files: ["frontend/scripts/**/*.ts"],
        languageOptions: {globals: globals.node},
    },
    {
        files: ["frontend/public/push-sw.js", "frontend/public/sw.js"],
        languageOptions: {globals: globals.serviceworker},
    },
    {
        files: ["*.{js,ts}"],
        // Root config programs run in Node, not in the browser.
        languageOptions: {globals: globals.node},
    },
    {
        files: ["deploy/lms-content/h5p/{content-policy,launch}.mjs"],
        languageOptions: {globals: globals.browser},
    },
    {
        files: ["deploy/lms-content/h5p/virtual-files.js"],
        languageOptions: {globals: globals.serviceworker},
    },
);
