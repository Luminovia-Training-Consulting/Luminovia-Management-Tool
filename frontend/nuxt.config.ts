import { mkdirSync, writeFileSync } from 'node:fs'
import type { IncomingMessage, ServerResponse } from 'node:http'
import { fileURLToPath } from 'node:url'
import { buildOpenApiDocuments } from './scripts/sync-dist.ts'
import { applyInitialTheme } from './shared/theme.ts'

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

const portalOpenApiPlugin = {
  name: 'portal-openapi-document',
  configureServer(server: {
    middlewares: {
      use: (handler: (req: IncomingMessage, res: ServerResponse, next: () => void) => void) => void
    }
  }) {
    let cached: ReturnType<typeof buildOpenApiDocuments> | undefined
    server.middlewares.use((req, res, next) => {
      const path = req.url?.split('?', 1)[0]
      if (
        (path !== '/api/openapi.json' && path !== '/api/explorer.json') ||
        (req.method !== 'GET' && req.method !== 'HEAD')
      ) {
        next()
        return
      }
      cached ??= buildOpenApiDocuments()
      const body = path === '/api/openapi.json' ? cached.openApiJson : cached.explorerJson
      res.setHeader('Content-Type', 'application/json; charset=utf-8')
      res.setHeader('X-Content-Type-Options', 'nosniff')
      res.setHeader('Cache-Control', 'no-store')
      res.end(req.method === 'HEAD' ? undefined : body)
    })
  },
}

export default defineNuxtConfig({
  ...(customBuildDir ? { buildDir: customBuildDir } : {}),
  future: { compatibilityVersion: 5 },
  nitroLegacy: false,
  nitro: {
    minify: true,
    publicAssets: [{ dir: assets, baseURL: '/' }],
  },
  compatibilityDate: '2026-01-01',
  ssr: false,
  devtools: { enabled: false },
  experimental: { entryImportMap: false, appManifest: false },
  modules: ['@nuxt/ui'],
  ui: {
    fonts: false,
    colorMode: false,
    experimental: {
      componentDetection: true,
    },
  },
  icon: {
    provider: 'none',
    fallbackToApi: false,
    iconifyApiEndpoint: '',
    collections: ['lucide'],
    mode: 'css',
    clientBundle: {
      scan: {
        globInclude: ['app/**/*.{vue,ts}'],
        globExclude: ['node_modules', 'dist', 'build', 'coverage', 'tests', '.*'],
      },
      sizeLimitKb: 512,
    },
  },
  components: { dirs: [] },
  css: ['~/assets/main.css'],
  vite: {
    define: { __VUE_OPTIONS_API__: false },
    worker: { format: 'es' },
    ...(customBuildDir
      ? { cacheDir: fileURLToPath(new URL(`./${customBuildDir}/vite-cache`, import.meta.url)) }
      : {}),
    plugins: [portalOpenApiPlugin, ...(academyTracePlugin ? [academyTracePlugin] : [])],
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
            minSize: 10000,
            groups: [
              {
                name: 'supabase',
                test: /node_modules[\\/]@supabase[\\/]/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'tanstack-query',
                test: /node_modules[\\/]@tanstack[\\/](?:vue-query|query-core)[\\/]/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'tanstack-table',
                test: /node_modules[\\/]@tanstack[\\/](?:vue-table|table-core|vue-virtual|virtual-core)[\\/]/,
                includeDependenciesRecursively: false,
              },
              { name: 'zod', test: /node_modules[\\/]zod[\\/]/, includeDependenciesRecursively: false },
              {
                name: 'zip-js',
                test: /node_modules[\\/]@zip\.js[\\/]/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'finance-charts',
                test: /frontend[\\/]app[\\/]components[\\/]atoms[\\/]Finance(?:BarChart|Donut|LineChart)\.vue(?:$|\?)/,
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
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/](?:Course(?!(?:AdminEditDialog|CatalogueExportDialog|Assignment|Submission|Classroom|Lessons|Quiz|Roster|Grade|Studio|Room|Materials|H5p|Scorm|Lti|QuestionBank|Exams|TimedExam|TextExam|Enrolment|Withdrawal))|Template|Readiness|Delivery|Exchange)/,
                includeDependenciesRecursively: false,
              },
              {
                name: 'lazy-lms',
                test: /frontend[\\/]app[\\/]components[\\/](?:organisms|templates)[\\/](?:Course(?:Classroom|Lessons|Quiz|Roster|Grade|Studio|Room|Materials|H5p|Scorm|Lti|QuestionBank|Exams|TimedExam|TextExam|Enrolment|Withdrawal)|ExamGradeImportModal|Lesson|Lms|Lti|Academy(?!Create|Grants|Branding|Licence|PublicLinks))/,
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
      h5pContentHost: process.env.NUXT_PUBLIC_H5P_CONTENT_HOST ?? process.env.VITE_H5P_CONTENT_HOST ?? '',
      scormRuntimeDomain:
        process.env.NUXT_PUBLIC_SCORM_RUNTIME_DOMAIN ?? process.env.VITE_SCORM_RUNTIME_DOMAIN ?? '',
      scormRuntimeTestOrigin:
        process.env.NODE_ENV === 'production'
          ? ''
          : (process.env.NUXT_PUBLIC_SCORM_RUNTIME_TEST_ORIGIN ??
            process.env.VITE_SCORM_RUNTIME_TEST_ORIGIN ??
            ''),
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
