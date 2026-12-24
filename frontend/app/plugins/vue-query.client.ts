import { defineNuxtPlugin } from '#app'
import { VueQueryPlugin } from '@tanstack/vue-query'
import { portalQueryClient } from '~/lib/query-client'

/** Register the shared in-memory TanStack Query client for the Nuxt SPA. */
export default defineNuxtPlugin((nuxtApp) => {
  nuxtApp.vueApp.use(VueQueryPlugin, {
    queryClient: portalQueryClient,
  })
})
