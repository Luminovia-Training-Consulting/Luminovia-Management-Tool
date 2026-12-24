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
    '/administration/**': { ssr: false },
    '/control-center/**': { ssr: false },
    '/client/**': { ssr: false },
    '/clients/**': { ssr: false },
    '/finance/**': { ssr: false },
    '/settings/**': { ssr: false },
    '/changes/**': { ssr: false },
    '/courses/**': { ssr: false },
    '/templates/**': { ssr: false },
    '/jobs/**': { ssr: false },
    '/job-board/**': { ssr: false },
    '/people/**': { ssr: false },
    '/companies/**': { ssr: false },
    '/calendar/**': { ssr: false },
    '/timetable/**': { ssr: false },
    '/lms/**': { ssr: false },
    '/learning/**': { ssr: false },
    '/topics/**': { ssr: false },
    '/support/**': { ssr: false },
    '/chat/**': { ssr: false },
    '/chats/**': { ssr: false },
    '/communication/**': { ssr: false },
    '/announcements/**': { ssr: false },
    '/notifications/**': { ssr: false },
    '/orders/**': { ssr: false },
    '/contracts/**': { ssr: false },
    '/enquiries/**': { ssr: false },
    '/files/**': { ssr: false },
    '/delivery/**': { ssr: false },
    '/readiness/**': { ssr: false },
    '/workbench/**': { ssr: false },
    '/profile/**': { ssr: false },
    '/security/**': { ssr: false },
    '/my-reviews/**': { ssr: false },
    '/search/**': { ssr: false },
    '/assistance/**': { ssr: false },
    '/forum/**': { ssr: false },
    '/api/**': { ssr: false },
    '/lti/**': { ssr: false },
    '/auth/**': { ssr: false },
    '/reset': { ssr: false },
    '/reset-status': { ssr: false },
  },
  devtools: { enabled: false },
  experimental: { entryImportMap: false, appManifest: false },
  modules: ['shadcn-nuxt'],
  shadcn: { prefix: 'Ui', componentDir: './app/components/shadcn' },
  components: false,
  css: ['~/assets/main.css'],
  vite: {
    define: { __VUE_OPTIONS_API__: false },
    worker: { format: 'es' },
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
                name: 'finance-charts',
                test: /frontend[\\/]app[\\/]components[\\/]atoms[\\/]Finance(?:BarChart|Donut|LineChart)\.vue(?:$|\?)/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'ui-primitives',
                test: /frontend[\\/]app[\\/]components[\\/](?:ui|atoms)[\\/](?!Finance(?:BarChart|Donut|LineChart)\.vue(?:$|\?))/,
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
              {
                name: 'lazy-admin',
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/](?:Admin(?!LecturerBlocks)|ControlCenter|Academy(?:Create|Grants|Branding|Licence))/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'lazy-finance',
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/]Finance(?!Analytics\.vue(?:$|\?))/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'lazy-comms',
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/](?:Chat|Forum|Support|File|Notification(?!BellPopover\.vue(?:$|\?))|Announcement(?!(?:Banners|Card)\.vue(?:$|\?))|Assistance)/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'lazy-directory',
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/](?:People(?!Evidence\.vue(?:$|\?))|Person|Profile|Compan(?!yRoster\.vue(?:$|\?))|Topic|Review|Account)/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'lazy-courses',
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/](?:Course(?!(?:AdminEditDialog|CatalogueExportDialog|Assignments|Submissions|Classroom|Lessons|Quiz|Roster|Grade|Studio|Materials)\.vue(?:$|\?))|Template|Readiness|Delivery|Exchange)/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'lazy-lms',
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/](?:Course(?:Classroom|Lessons|Quiz|Roster|Grade|Studio|Materials)|Lesson|Lms|Lti|Academy(?!Create|Grants|Branding|Licence))/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'lazy-jobs',
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/](?:Job|Order|Enquiry|Assignment(?!Preview\.vue(?:$|\?)))/,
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
