import tailwindcss from '@tailwindcss/vite'
import { mkdirSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { applyInitialTheme } from './shared/theme'

// Keep the pre-paint script same-origin under the production CSP.
const assets = fileURLToPath(new URL('./.theme/', import.meta.url))
mkdirSync(assets, { recursive: true })
writeFileSync(assets + 'theme.js', '(' + applyInitialTheme.toString() + ')()')

export default defineNuxtConfig({
  nitro: { publicAssets: [{ dir: assets, baseURL: '/' }] },
  compatibilityDate: '2026-01-01',
  ssr: false,
  devtools: { enabled: false },
  modules: ['shadcn-nuxt'],
  shadcn: { prefix: 'Ui', componentDir: './app/components/shadcn' },
  components: false,
  css: ['~/assets/main.css'],
  vite: {
    plugins: [tailwindcss()],
    build: {
      rolldownOptions: {
        output: {
          codeSplitting: { groups: [{ name: 'supabase', test: /node_modules[\\/]@supabase[\\/]/ }] },
        },
      },
    },
  },
  runtimeConfig: { public: { supabaseUrl: '', supabasePublishableKey: '', buildId: 'local' } },
  app: {
    head: {
      htmlAttrs: { lang: 'de' },
      title: 'Luminovia',
      script: [{ src: '/theme.js', tagPosition: 'head', tagPriority: 'critical' }],
    },
  },
  telemetry: false,
})
