import { defineConfig } from '@playwright/test'
import base from './playwright.config'
import { acceptanceServer } from './scripts/acceptance-server'
const webServer = acceptanceServer(true)
const baseURL = webServer.url
export default defineConfig({
  ...base,
  testDir: 'e2e-academy',
  workers: 1,
  use: { ...base.use, baseURL },
  webServer,
})
