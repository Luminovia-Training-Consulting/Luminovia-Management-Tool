import { defineConfig } from '@playwright/test'

const backendTarget = process.env.LV_LIVE_BACKEND_TARGET ?? ''
const publishableKey = process.env.LV_LIVE_PUBLISHABLE_KEY ?? ''
const port = Number(process.env.LV_LIVE_PORT ?? 39227)
if (!Number.isSafeInteger(port) || port < 1024 || port > 65535) {
  throw new Error('Invalid LV_LIVE_PORT')
}
const baseURL = `http://127.0.0.1:${port}`

export default defineConfig({
  testDir: 'e2e-live',
  workers: 1,
  timeout: 60_000,
  use: { baseURL, channel: process.env.CHROME_CHANNEL, trace: 'off' },
  ...(backendTarget && publishableKey
    ? {
        webServer: {
          command: `npm run dev -- --host 127.0.0.1 --port ${port}`,
          url: baseURL,
          timeout: 120_000,
          env: {
            NUXT_DEV_BACKEND_TARGET: backendTarget,
            NUXT_PUBLIC_SUPABASE_URL: `${baseURL}/backend`,
            NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY: publishableKey,
            NUXT_PUBLIC_BUILD_ID: 'live-test',
            NUXT_PUBLIC_INSTALLATION_EDITION: process.env.LV_LIVE_EDITION ?? 'internal',
            NUXT_PUBLIC_INSTALLATION_ID: process.env.LV_LIVE_INSTALLATION_ID ?? '',
          },
        },
      }
    : {}),
  projects: [
    {
      name: 'live-desktop',
      use: { viewport: { width: 1440, height: 900 }, colorScheme: 'light' },
    },
  ],
})
