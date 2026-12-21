import { defineConfig } from '@playwright/test'
import base from './playwright.config'
const baseURL = 'http://127.0.0.1:39147'
export default defineConfig({
  ...base,
  testDir: 'e2e-academy',
  workers: 1,
  use: { ...base.use, baseURL },
  webServer: {
    command:
      process.env.LV_STATIC_TEST === '1'
        ? 'npm run build && npm run preview -- --port 39147'
        : 'npm run dev -- --host 127.0.0.1 --port 39147',
    url: baseURL,
    timeout: 120000,
    env: {
      NUXT_PUBLIC_SUPABASE_URL: baseURL + '/backend',
      NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY: 'sb_publishable_isolated_web_acceptance',
      NUXT_PUBLIC_BUILD_ID: 'test',
      NUXT_PUBLIC_INSTALLATION_EDITION: 'customer-managed',
      NUXT_PUBLIC_INSTALLATION_ID: '62a54f84-d612-4b2c-a19b-4acd5577d93f',
    },
  },
})
