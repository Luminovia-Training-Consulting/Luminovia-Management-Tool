import tailwindcss from '@tailwindcss/vite'
import { mkdirSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { applyInitialTheme } from './shared/theme'

// Keep the pre-paint script same-origin under the production CSP.
const assets = fileURLToPath(new URL('./.theme/', import.meta.url))
mkdirSync(assets, { recursive: true })
writeFileSync(assets + 'theme.js', '(' + applyInitialTheme.toString() + ')()')

const devBackendTarget = process.env.NUXT_DEV_BACKEND_TARGET
const deliveryTrace = process.env.PORTAL_ACADEMY_DELIVERY_TRACE
const rawBuildDir = process.env.NUXT_BUILD_DIR?.trim()
const customBuildDir = rawBuildDir && /^\.nuxt-[A-Za-z0-9_-]+$/.test(rawBuildDir) ? rawBuildDir : undefined

type TraceChunk = {
  type: string
  fileName: string
  modules?: Record<string, { renderedLength: number }>
}

const academyTracePlugin = deliveryTrace
  ? {
      name: 'academy-browser-trace',
      apply: 'build' as const,
      /** Record rendered node_modules chunks privately; the trace never enters build output. */
      generateBundle(
        this: { environment?: { name?: string } },
        _options: unknown,
        output: Record<string, TraceChunk>,
      ) {
        if (this.environment?.name && this.environment.name !== 'client') return
        const trace: Record<string, string[]> = {}
        for (const chunk of Object.values(output)) {
          if (chunk.type !== 'chunk' || !chunk.modules) continue
          trace[chunk.fileName] = Object.entries(chunk.modules)
            .filter(([id, mod]) => id.includes('/node_modules/') && mod.renderedLength > 0)
            .map(([id]) => id)
        }
        writeFileSync(deliveryTrace, JSON.stringify(trace), { mode: 0o600 })
      },
    }
  : undefined

export default defineNuxtConfig({
  ...(customBuildDir ? { buildDir: customBuildDir } : {}),
  nitro: {
    minify: true,
    publicAssets: [{ dir: assets, baseURL: '/' }],
  },
  compatibilityDate: '2026-01-01',
  ssr: false,
  routeRules: {
    '/admin/**': { ssr: false },
    '/admin-*': { ssr: false },
    '/administration/**': { ssr: false },
    '/control-center/**': { ssr: false },
    '/client/**': { ssr: false },
    '/finance/**': { ssr: false },
    '/settings/**': { ssr: false },
    '/changes/**': { ssr: false },
    '/courses/**': { ssr: false },
    '/templates/**': { ssr: false },
    '/jobs/**': { ssr: false },
    '/people/**': { ssr: false },
    '/companies/**': { ssr: false },
    '/calendar/**': { ssr: false },
    '/messages/**': { ssr: false },
    '/lms/**': { ssr: false },
    '/academy-access/**': { ssr: false },
    '/academy-audit/**': { ssr: false },
    '/academy-mail/**': { ssr: false },
  },
  devtools: { enabled: false },
  experimental: { entryImportMap: false, appManifest: false },
  modules: ['shadcn-nuxt'],
  shadcn: { prefix: 'Ui', componentDir: './app/components/shadcn' },
  components: false,
  css: ['~/assets/main.css'],
  vite: {
    define: { __VUE_OPTIONS_API__: false },
    ...(customBuildDir
      ? { cacheDir: fileURLToPath(new URL(`./${customBuildDir}/vite-cache`, import.meta.url)) }
      : {}),
    plugins: [tailwindcss(), ...(academyTracePlugin ? [academyTracePlugin] : [])],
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
      target: 'es2022',
      sourcemap: false,
      reportCompressedSize: false,
      cssMinify: 'lightningcss',
      rolldownOptions: {
        checks: { pluginTimings: false },
        output: {
          codeSplitting: {
            groups: [
              { name: 'supabase', test: /node_modules[\\/]@supabase[\\/]/ },
              { name: 'reka-ui', test: /node_modules[\\/]reka-ui[\\/]/ },
              { name: 'lucide-vue-next', test: /node_modules[\\/]lucide-vue-next[\\/]/ },
              { name: 'luxon', test: /node_modules[\\/]luxon[\\/]/ },
              { name: 'zod', test: /node_modules[\\/]zod[\\/]/ },
              { name: 'zip-js', test: /node_modules[\\/]@zip\.js[\\/]/ },
              {
                name: 'ui-primitives',
                test: /frontend[\\/]app[\\/]components[\\/](?:ui|atoms)[\\/]/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'shared-molecules',
                test: /frontend[\\/]app[\\/]components[\\/]molecules[\\/]/,
                minShareCount: 2,
                includeDependenciesRecursively: false,
              },
              {
                name: 'portal-lib',
                test: /frontend[\\/]app[\\/]lib[\\/]/,
                minShareCount: 2,
                includeDependenciesRecursively: false,
              },
              {
                name: 'shared-domain',
                test: /frontend[\\/]shared[\\/]/,
                minShareCount: 2,
                includeDependenciesRecursively: false,
              },
            ],
          },
        },
      },
    },
  },
  runtimeConfig: {
    public: {
      supabaseUrl: process.env.NUXT_PUBLIC_SUPABASE_URL ?? process.env.VITE_SUPABASE_URL ?? '',
      supabasePublishableKey:
        process.env.NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY ?? process.env.VITE_SUPABASE_PUBLISHABLE_KEY ?? '',
      // Not named after NUXT_PUBLIC_BUILD_ID: Nuxt's env override would parse a hex SHA such as
      // 6e83480 as the number 6e83480 (Infinity). The id is baked in at build time as a string.
      releaseLabel: String(process.env.NUXT_PUBLIC_BUILD_ID ?? 'local'),
      installationId: process.env.NUXT_PUBLIC_INSTALLATION_ID ?? '',
      installationEdition: process.env.NUXT_PUBLIC_INSTALLATION_EDITION ?? 'internal',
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
        { name: 'theme-color', media: '(prefers-color-scheme: light)', content: '#f3f5f9' },
        { name: 'theme-color', media: '(prefers-color-scheme: dark)', content: '#161b26' },
        { name: 'color-scheme', content: 'light dark' },
        { name: 'apple-mobile-web-app-capable', content: 'yes' },
        { name: 'apple-mobile-web-app-status-bar-style', content: 'black-translucent' },
        { name: 'apple-mobile-web-app-title', content: 'Luminovia' },
      ],
      link: [
        { rel: 'manifest', href: '/manifest.webmanifest' },
        { rel: 'icon', type: 'image/png', href: '/icons/icon-192.png' },
        { rel: 'apple-touch-icon', href: '/icons/apple-touch-icon.png' },
      ],
      script: [{ src: '/theme.js', tagPosition: 'head', tagPriority: 'critical' }],
    },
  },
  typescript: {
    strict: true,
    tsConfig: {
      compilerOptions: {
        strict: true,
        noUnusedLocals: true,
        noUnusedParameters: true,
        noImplicitReturns: true,
      },
    },
    sharedTsConfig: {
      compilerOptions: {
        strict: true,
        noUnusedLocals: true,
        noUnusedParameters: true,
        noImplicitReturns: true,
      },
    },
    nodeTsConfig: {
      compilerOptions: {
        strict: true,
        noUnusedLocals: true,
        noUnusedParameters: true,
        noImplicitReturns: true,
      },
    },
  },
  telemetry: false,
})
