import { defineConfig } from '@playwright/test'
import { acceptanceServer } from './scripts/acceptance-server'
const webServer = acceptanceServer()
const baseURL = webServer.url
export default defineConfig({
  testDir: 'e2e',
  workers: 2,
  timeout: 60000,
  expect: { timeout: 15_000 },
  use: { baseURL, channel: process.env.CHROME_CHANNEL, trace: 'off' },
  webServer,
  projects: ['light', 'dark'].flatMap((mode) =>
    [390, 1440].map((width) => ({
      name: mode + '-' + width,
      use: { viewport: { width, height: 900 }, colorScheme: mode as 'light' | 'dark' },
    })),
  ),
})
