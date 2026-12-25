import { useState } from '#imports'
import de from '@nuxt/ui/runtime/locale/de.js'
import { computed, effectScope, getCurrentInstance, onMounted, shallowRef, watch } from 'vue'
import {
  applyDocumentLocale,
  LOCALE_STORAGE_KEY,
  pickText,
  readStoredLocale,
  translateTerm,
  writeStoredLocale,
  type AppLocale,
  type TerminologyKey,
} from '~/lib/i18n'

export type UiLocale = typeof de

const watchedLocales = new WeakSet<object>()
const listenedWindows = new WeakSet<object>()
const localeWatcherScope = effectScope(true)
const englishUiLocale = shallowRef<UiLocale | null>(null)
let englishLocalePromise: Promise<void> | null = null
let activeLocaleRef: { value: AppLocale } | null = null

function ensureEnglishUiLocale(next: AppLocale): void {
  if (next !== 'en' || englishUiLocale.value || englishLocalePromise) return
  englishLocalePromise = import('@nuxt/ui/runtime/locale/en.js')
    .then((mod) => {
      englishUiLocale.value = mod.default
    })
    .catch(() => {
      /* Keep synchronous fallback locale if lazy locale chunk fails to load. */
    })
    .finally(() => {
      englishLocalePromise = null
    })
}

function handleStorage(event: StorageEvent): void {
  if (event.key !== LOCALE_STORAGE_KEY || (event.newValue !== 'de' && event.newValue !== 'en')) return
  const target = activeLocaleRef
  if (!target) return
  if (target.value !== event.newValue) target.value = event.newValue
  applyDocumentLocale(event.newValue)
  ensureEnglishUiLocale(event.newValue)
}

function attachStorageListener(): void {
  if (typeof window === 'undefined' || typeof window.addEventListener !== 'function') return
  if (listenedWindows.has(window)) return
  listenedWindows.add(window)
  window.addEventListener('storage', handleStorage)
}

export function useLocalePreference() {
  return useState<AppLocale>('locale', () => 'de')
}

export function useLocaleUserChanged() {
  return useState<boolean>('locale-user-changed', () => false)
}

export function useUiLocale() {
  const locale = useLocalePreference()
  const userChanged = useLocaleUserChanged()
  const initialized = useState<boolean>('locale-initialized', () => false)

  activeLocaleRef = locale
  attachStorageListener()
  ensureEnglishUiLocale(locale.value)

  function applyLocal(next: AppLocale) {
    locale.value = next
    writeStoredLocale(next)
    applyDocumentLocale(next)
    ensureEnglishUiLocale(next)
  }

  function hydrateLocale(next: AppLocale) {
    if (userChanged.value) return
    applyLocal(next)
  }

  function word(deText: string, enText: string): string {
    return pickText(locale.value, deText, enText)
  }

  function term(key: TerminologyKey): string {
    return translateTerm(locale.value, key)
  }

  const isEnglish = computed(() => locale.value === 'en')
  const uiLocale = computed<UiLocale>(() => (locale.value === 'en' ? (englishUiLocale.value ?? de) : de))

  if (getCurrentInstance()) {
    onMounted(() => {
      if (initialized.value) {
        applyDocumentLocale(locale.value)
        ensureEnglishUiLocale(locale.value)
        return
      }
      initialized.value = true
      const stored = readStoredLocale()
      if (stored && !userChanged.value) locale.value = stored
      applyDocumentLocale(locale.value)
      ensureEnglishUiLocale(locale.value)
    })
  }

  if (!watchedLocales.has(locale)) {
    watchedLocales.add(locale)
    localeWatcherScope.run(() => {
      watch(locale, (value) => {
        if (readStoredLocale() !== value) writeStoredLocale(value)
        applyDocumentLocale(value)
        ensureEnglishUiLocale(value)
      })
    })
  }

  return {
    locale,
    userChanged,
    uiLocale,
    isEnglish,
    word,
    term,
    applyLocal,
    hydrateLocale,
    resetLocaleOverride: () => {
      userChanged.value = false
    },
  }
}
