import tailwindcss from '@tailwindcss/vite'
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { applyInitialTheme } from './shared/theme'

// Keep the pre-paint script same-origin under the production CSP.
const assets = fileURLToPath(new URL('./.theme/', import.meta.url))
mkdirSync(assets + 'icons', { recursive: true })
writeFileSync(assets + 'theme.js', '(' + applyInitialTheme.toString() + ')()')
// Both clients must use the same push binding and generic notification text.
// Copy only public push assets, never the other client's service-worker cache.
for (const name of ['push-sw.js', 'icons/icon-192.png']) {
  copyFileSync(new URL('../public/' + name, import.meta.url), assets + name)
}

const devBackendTarget = process.env.NUXT_DEV_BACKEND_TARGET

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
    ...(devBackendTarget
      ? {
          server: {
            proxy: {
              '/backend': {
                target: devBackendTarget,
                changeOrigin: true,
                ws: true,
                rewrite: (path: string) => path.replace(/^\/backend/, ''),
              },
            },
          },
        }
      : {}),
    build: {
      rolldownOptions: {
        output: {
          codeSplitting: {
            groups: [
              { name: 'supabase', test: /node_modules[\\/]@supabase[\\/]/ },
              { name: 'reka-ui', test: /node_modules[\\/]reka-ui[\\/]/ },
              { name: 'lucide-vue-next', test: /node_modules[\\/]lucide-vue-next[\\/]/ },
              { name: 'luxon', test: /node_modules[\\/]luxon[\\/]/ },
            ],
          },
        },
      },
    },
  },
  runtimeConfig: {
    public: {
      supabaseUrl: '',
      supabasePublishableKey: '',
      buildId: 'local',
      installationId: '',
      installationEdition: 'internal',
    },
  },
  app: {
    buildAssetsDir: '/assets/',
    head: {
      htmlAttrs: { lang: 'de' },
      title: 'Luminovia',
      meta: [
        { name: 'viewport', content: 'width=device-width, initial-scale=1, viewport-fit=cover' },
        { name: 'description', content: 'Luminovia Management- und Lernportal' },
        { name: 'theme-color', media: '(prefers-color-scheme: light)', content: '#f4f6fa' },
        { name: 'theme-color', media: '(prefers-color-scheme: dark)', content: '#131820' },
        { name: 'color-scheme', content: 'light dark' },
      ],
      link: [{ rel: 'icon', type: 'image/png', href: '/icons/icon-192.png' }],
      script: [{ src: '/theme.js', tagPosition: 'head', tagPriority: 'critical' }],
    },
  },
  telemetry: false,
})
