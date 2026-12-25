import { useHead, useState, useRuntimeConfig } from '#imports'
import { computed, onMounted, onUnmounted } from 'vue'
import { usePortal } from './usePortal'
import { readPublicBrand, type PublicBrand, type PublicLogo } from '~/lib/portal-brand'
import { withReadRetry } from '~/lib/read-retry'
/** Static Luminovia marks used whenever an installation has not uploaded its own logo. */
export const brandMarkFallback = '/brand/luminovia-logo-mark-160.webp'
export const brandFullFallback = '/brand/luminovia-logo-full.webp'
let request: AbortController | undefined
let last = 0
export function usePortalBrand() {
  const client = usePortal()
  const state = useState<{ appearance: PublicBrand | null; asset: PublicLogo | null }>(
    'public-brand',
    () => ({ appearance: null, asset: null }),
  )
  const configured = useRuntimeConfig().public.installationId
  const pin = useState<string | undefined>('public-brand-installation', () => configured || undefined)
  const installation = computed(() => configured || pin.value)
  const name = computed(() => state.value.appearance?.name ?? 'Luminovia')
  const logo = computed(() =>
    state.value.asset?.png_base64 ? 'data:image/png;base64,' + state.value.asset.png_base64 : undefined,
  )
  /** Logo for navigation chrome: the uploaded logo, else the static mark. */
  const mark = computed(() => logo.value ?? brandMarkFallback)
  /** Logo for the login page: the uploaded logo, else the full static logo. */
  const fullLogo = computed(() => logo.value ?? brandFullFallback)
  async function refresh(force = false) {
    if (!client || (!force && (request || Date.now() - last < 30000))) return
    request?.abort()
    const controller = new AbortController()
    request = controller
    try {
      const next = await withReadRetry(() => readPublicBrand(client, controller.signal, installation.value), {
        signal: controller.signal,
      })
      if (!controller.signal.aborted) {
        pin.value ??= next.appearance?.installation_id ?? next.asset?.installation_id
        state.value = next
        last = Date.now()
      }
    } catch {
      // Preserve existing valid branding without locking out retries on transient failures.
    } finally {
      if (request === controller) {
        request = undefined
      }
    }
  }
  function resume() {
    void refresh()
  }
  onMounted(() => {
    resume()
    window.addEventListener('focus', resume)
    window.addEventListener('online', resume)
  })
  onUnmounted(() => {
    window.removeEventListener('focus', resume)
    window.removeEventListener('online', resume)
  })
  useHead(() => ({
    meta: state.value.appearance?.theme_color
      ? [{ name: 'theme-color', content: state.value.appearance.theme_color }]
      : [],
  }))
  return { name, logo, mark, fullLogo, refresh, installation }
}
