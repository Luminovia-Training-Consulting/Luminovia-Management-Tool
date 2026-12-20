import { useNuxtApp } from '#app'
import type { PortalAuth } from '~/lib/portal-auth'

export function usePortalAuth(): PortalAuth {
  return useNuxtApp().$portalAuth
}
