import { defineConfig } from '@playwright/test'

const browserStage = process.env.PORTAL_BROWSER_STAGE?.trim()
const baseURL = process.env.E2E_BASE_URL ?? 'http://127.0.0.1:5273'

export default defineConfig({
  testDir: 'e2e-live',
  workers: 1,
  retries: 0,
  timeout: 60_000,
  expect: { timeout: 15_000 },
  ...(browserStage
    ? {
        outputDir: `../.local/browser/${browserStage}/results`,
        reporter: [
          ['list'],
          ['json', { outputFile: `../.local/browser/${browserStage}/report.json` }],
        ],
      }
    : {}),
  use: {
    baseURL,
    channel: process.env.CHROME_CHANNEL || undefined,
    trace: 'off',
  },
  projects: [
    {
      name: 'desktop-chromium',
      use: { viewport: { width: 1440, height: 900 }, colorScheme: 'light' },
    },
    {
      name: 'mobile-chromium',
      use: { viewport: { width: 390, height: 844 }, colorScheme: 'light' },
    },
  ],
})
