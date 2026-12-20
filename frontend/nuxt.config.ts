import tailwindcss from '@tailwindcss/vite'
export default defineNuxtConfig({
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
