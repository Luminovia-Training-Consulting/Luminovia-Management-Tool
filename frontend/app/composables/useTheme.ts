import { onMounted, onUnmounted, watch } from 'vue'
import { useRuntimeConfig, useState } from '#imports'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'

export type ThemeChoice = 'light' | 'dark' | 'system'

const THEME_STORAGE_KEY = 'luminovia.theme'

export function useThemePreference() {
  return useState<ThemeChoice>('theme', () => storedThemeChoice() ?? 'system')
}

function useThemeSyncState() {
  return {
    suppressDepth: useState<number>('theme-suppress-persist', () => 0),
    userChanged: useState<boolean>('theme-user-changed', () => false),
  }
}

function applyThemeToDom(value: ThemeChoice, media?: MediaQueryList) {
  if (typeof document === 'undefined') return
  const root = document.documentElement
  const prefersDark =
    media?.matches ??
    (typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia('(prefers-color-scheme: dark)').matches
      : false)
  root.classList.toggle('dark', value === 'dark' || (value === 'system' && prefersDark))
  // Keep the PWA status bar on the chosen canvas even when it differs from the OS scheme.
  // Branded overrides (meta without media) are left untouched.
  const canvas = getComputedStyle(root).getPropertyValue('--canvas').trim()
  if (canvas) {
    for (const meta of document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"][media]'))
      meta.content = canvas
  }
}

function storeTheme(value: ThemeChoice) {
  if (typeof window === 'undefined') return
  try {
    localStorage.setItem(THEME_STORAGE_KEY, value)
  } catch {
    /* Storage can be disabled. Keep in-memory preference. */
  }
}

function clearStoredTheme() {
  if (typeof window === 'undefined') return
  try {
    localStorage.removeItem(THEME_STORAGE_KEY)
  } catch {
    /* Storage can be disabled. */
  }
}

function storedThemeChoice(): ThemeChoice | null {
  if (typeof window === 'undefined') return null
  try {
    const saved = localStorage.getItem(THEME_STORAGE_KEY)
    return saved === 'light' || saved === 'dark' || saved === 'system' ? saved : null
  } catch {
    return null
  }
}

export function hydrateTheme(value: ThemeChoice, options?: { force?: boolean }) {
  const preference = useThemePreference()
  const { suppressDepth, userChanged } = useThemeSyncState()
  if (!options?.force && (userChanged.value || storedThemeChoice() !== null)) return
  suppressDepth.value++
  try {
    if (options?.force) userChanged.value = true
    preference.value = value
    storeTheme(value)
    applyThemeToDom(value)
  } finally {
    suppressDepth.value = Math.max(0, suppressDepth.value - 1)
  }
}

export function resetThemeOverride() {
  const { userChanged } = useThemeSyncState()
  userChanged.value = false
}

export function resetTheme() {
  const preference = useThemePreference()
  const { suppressDepth, userChanged } = useThemeSyncState()
  suppressDepth.value++
  try {
    userChanged.value = false
    clearStoredTheme()
    preference.value = 'system'
    applyThemeToDom('system')
  } finally {
    suppressDepth.value = Math.max(0, suppressDepth.value - 1)
  }
}

export function useTheme() {
  const preference = useThemePreference()
  const { suppressDepth, userChanged } = useThemeSyncState()
  const client = usePortal()
  const { authenticated, session, permissions } = usePortalAuth()
  const { capabilities } = useInstallation()
  const runtimeEdition = useRuntimeConfig().public.installationEdition
  let media: MediaQueryList | undefined
  let persistController: AbortController | undefined
  let wasAuthenticated = authenticated.value
  let lastUserId = authenticated.value ? (session.value?.user.id ?? '') : ''

  function apply() {
    applyThemeToDom(preference.value, media)
  }

  function onStorage(event: StorageEvent) {
    if (event.key !== THEME_STORAGE_KEY) return
    const next = event.newValue
    if (next === null) {
      if (preference.value === 'system') return
      suppressDepth.value++
      try {
        preference.value = 'system'
        apply()
      } finally {
        suppressDepth.value = Math.max(0, suppressDepth.value - 1)
      }
      return
    }
    if (next !== 'light' && next !== 'dark' && next !== 'system') return
    if (preference.value === next) return
    suppressDepth.value++
    try {
      preference.value = next
      apply()
    } finally {
      suppressDepth.value = Math.max(0, suppressDepth.value - 1)
    }
  }

  async function persist(value: ThemeChoice): Promise<boolean> {
    persistController?.abort()
    const activeSession = session.value
    if (!client || !authenticated.value || !activeSession) return true
    const controller = new AbortController()
    persistController = controller
    const academy = capabilities.value?.academy ?? runtimeEdition === 'academy'
    try {
      const { persistUiPreferencePatch } = await import('~/lib/account-settings')
      await persistUiPreferencePatch(
        {
          client,
          session: activeSession,
          permissions: permissions.value,
          signal: controller.signal,
          academy,
          writable: capabilities.value?.writable ?? true,
        },
        { theme: value },
      )
      return true
    } catch {
      /* Best effort: the choice already applies locally and persists in this browser. */
      return false
    } finally {
      if (persistController === controller) persistController = undefined
    }
  }

  onMounted(() => {
    media = matchMedia('(prefers-color-scheme: dark)')
    suppressDepth.value++
    try {
      const saved = storedThemeChoice()
      if (saved && !userChanged.value) preference.value = saved
    } finally {
      suppressDepth.value = Math.max(0, suppressDepth.value - 1)
    }
    apply()
    media.addEventListener('change', apply)
    window.addEventListener('storage', onStorage)
  })

  watch(
    preference,
    (value) => {
      apply()
      if (suppressDepth.value === 0) {
        storeTheme(value)
        userChanged.value = true
        void persist(value)
      }
    },
    { flush: 'sync' },
  )

  watch([authenticated, () => session.value?.user.id ?? ''], ([isAuth, userId]) => {
    if (!isAuth) {
      persistController?.abort()
      if (wasAuthenticated || lastUserId) {
        resetTheme()
      }
      wasAuthenticated = false
      lastUserId = ''
      return
    }
    if (lastUserId && userId && userId !== lastUserId) {
      persistController?.abort()
      resetTheme()
    }
    wasAuthenticated = true
    if (userId) lastUserId = userId
  })

  onUnmounted(() => {
    persistController?.abort()
    media?.removeEventListener('change', apply)
    if (typeof window !== 'undefined') window.removeEventListener('storage', onStorage)
  })
  return preference
}
