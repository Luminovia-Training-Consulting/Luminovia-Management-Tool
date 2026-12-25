import { useRuntimeConfig } from '#imports'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useUiLocale } from '~/composables/useUiLocale'
import type { AppLocale } from '~/lib/i18n'

export function useLocale() {
  const base = useUiLocale()
  const client = usePortal()
  const { authenticated, session, permissions } = usePortalAuth()
  const { capabilities } = useInstallation()
  const runtimeEdition = useRuntimeConfig().public.installationEdition

  async function setLocale(next: AppLocale): Promise<boolean> {
    base.userChanged.value = true
    base.applyLocal(next)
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

  return {
    locale: base.locale,
    uiLocale: base.uiLocale,
    isEnglish: base.isEnglish,
    word: base.word,
    term: base.term,
    setLocale,
    hydrateLocale: base.hydrateLocale,
    resetLocaleOverride: base.resetLocaleOverride,
  }
}
