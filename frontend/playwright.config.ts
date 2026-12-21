import { defineConfig } from '@playwright/test'
const baseURL = 'http://127.0.0.1:39127'
export default defineConfig({
  testDir: 'e2e',
  workers: 2,
  timeout: 60000,
  use: { baseURL, channel: process.env.CHROME_CHANNEL, trace: 'off' },
  webServer: {
    command:
      process.env.LV_STATIC_TEST === '1'
        ? 'npm run build && npm run preview -- --port 39127'
        : 'npm run dev -- --host 127.0.0.1 --port 39127',
    url: baseURL,
    timeout: 120000,
    env: {
      NUXT_PUBLIC_SUPABASE_URL: baseURL + '/backend',
      NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY: 'sb_publishable_isolated_web_acceptance',
      NUXT_PUBLIC_BUILD_ID: 'test',
    },
  },
  projects: ['light', 'dark'].flatMap((mode) =>
    [390, 1440].map((width) => ({
      name: mode + '-' + width,
      use: { viewport: { width, height: 900 }, colorScheme: mode as 'light' | 'dark' },
    })),
  ),
})
