/** ESLint boundaries for browser code, Node tools and shared configuration. */
import js from "@eslint/js";
import globals from "globals";
import tseslint from "typescript-eslint";
import hooks from "eslint-plugin-react-hooks";
import refresh from "eslint-plugin-react-refresh";

export default tseslint.config(
    {
        // Pinned upstream source and generated/private files are excluded from local JS lint rules.
        ignores: [
            "dist",
            "frontend/.theme",
            "frontend/.nuxt",
            "frontend/.output",
            "frontend/dist",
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
        files: ["frontend/public/**/*.js"],
        languageOptions: {globals: globals.browser},
    },
    {
        files: ["tests/frontend-checks/**/*.mjs", "vite-plugins/**/*.ts", "*.{js,ts}"],
        // Frontend check, Vite plugin and root config programs run in Node, not in the browser.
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
    {
        files: ["src/**/*.{ts,tsx}"],
        // Hook dependencies and Fast Refresh contracts apply to React source.
        plugins: {"react-hooks": hooks, "react-refresh": refresh},
        rules: {
            ...hooks.configs.recommended.rules,
            "react-refresh/only-export-components": [
                "warn",
                {allowConstantExport: true},
            ],
        },
    },
);
