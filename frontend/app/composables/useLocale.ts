import { useRuntimeConfig, useState } from '#imports'
import { computed, effectScope, getCurrentInstance, onMounted, watch } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  applyDocumentLocale,
  pickText,
  readStoredLocale,
  writeStoredLocale,
  type AppLocale,
} from '~/lib/i18n'

const watchedLocales = new WeakSet<object>()
const localeWatcherScope = effectScope(true)

export function useLocalePreference() {
  return useState<AppLocale>('locale', () => 'de')
}

export function useLocaleUserChanged() {
  return useState<boolean>('locale-user-changed', () => false)
}

export function useLocale() {
  const locale = useLocalePreference()
  const userChanged = useLocaleUserChanged()
  const initialized = useState<boolean>('locale-initialized', () => false)
  const client = usePortal()
  const { authenticated, session, permissions } = usePortalAuth()
  const { capabilities } = useInstallation()
  const runtimeEdition = useRuntimeConfig().public.installationEdition

  function applyLocal(next: AppLocale) {
    locale.value = next
    writeStoredLocale(next)
    applyDocumentLocale(next)
  }

  function hydrateLocale(next: AppLocale) {
    if (userChanged.value) return
    applyLocal(next)
  }

  async function setLocale(next: AppLocale): Promise<boolean> {
    userChanged.value = true
    applyLocal(next)
    const activeSession = session.value
    if (!client || !authenticated.value || !activeSession) return true
    const controller = new AbortController()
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
          writable: true,
        },
        { language: next },
      )
      return true
    } catch {
      /* Best effort: local language remains active immediately. */
      return false
    }
  }

  function word(de: string, en: string): string {
    return pickText(locale.value, de, en)
  }

  const isEnglish = computed(() => locale.value === 'en')

  if (getCurrentInstance()) {
    onMounted(() => {
      if (initialized.value) {
        applyDocumentLocale(locale.value)
        return
      }
      initialized.value = true
      const stored = readStoredLocale()
      if (stored && !userChanged.value) locale.value = stored
      applyDocumentLocale(locale.value)
    })
  }

  if (!watchedLocales.has(locale)) {
    watchedLocales.add(locale)
    localeWatcherScope.run(() => {
      watch(locale, (value) => {
        writeStoredLocale(value)
        applyDocumentLocale(value)
      })
    })
  }

  return {
    locale,
    isEnglish,
    word,
    setLocale,
    hydrateLocale,
    resetLocaleOverride: () => {
      userChanged.value = false
    },
  }
}
