import { afterEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { persistUiPreferencePatch } from '../app/lib/account-settings'
import type { Installation } from '../app/lib/installation'
import {
  applyDocumentLocale,
  formatCurrencyLocale,
  formatDateLocale,
  LOCALE_STORAGE_KEY,
  normalizeLocale,
  pickText,
  readStoredLocale,
  shellMessages,
  terminology,
  translateTerm,
  writeStoredLocale,
  type AppLocale,
  type TerminologyKey,
} from '../app/lib/i18n'
import {
  footerNavigation,
  hubRoutes,
  navLabel,
  navigation,
  parentRoute,
  routeTitle,
} from '../app/lib/navigation'
import { clearPortalQueries } from '../app/lib/query-client'

const stateStore = new Map<string, ReturnType<typeof ref>>()

vi.mock('#imports', () => ({
  useRuntimeConfig: () => ({ public: { installationEdition: 'internal' } }),
  useState: <T>(key: string, init?: () => T) => {
    let entry = stateStore.get(key)
    if (!entry) {
      entry = ref(init ? init() : undefined)
      stateStore.set(key, entry)
    }
    return entry
  },
}))

vi.mock('~/composables/useInstallation', () => ({
  useInstallation: () => ({ capabilities: ref(null) }),
}))

vi.mock('~/composables/usePortal', () => ({
  usePortal: () => null,
}))

vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    authenticated: ref(false),
    session: ref(null),
    permissions: ref([]),
  }),
}))

const session = { user: { id: 'actor', email: 'actor@example.invalid' }, access_token: 'sample' } as Session

const expectedTermKeys: readonly TerminologyKey[] = [
  'course',
  'courses',
  'courseRun',
  'lecturer',
  'lecturers',
  'participant',
  'participants',
  'company',
  'companies',
  'job',
  'jobs',
  'invoice',
  'invoices',
  'draft',
  'published',
  'confirmed',
  'archived',
  'save',
  'cancel',
  'delete',
  'edit',
  'search',
  'loading',
  'retry',
  'offline',
  'close',
  'export',
  'import',
]

function createMockWindow() {
  const store = new Map<string, string>()
  const listeners = new Map<string, Array<(event: StorageEvent) => void>>()
  const win = {
    localStorage: {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => {
        store.set(key, value)
      },
    },
    addEventListener: vi.fn((type: string, cb: (event: StorageEvent) => void) => {
      const list = listeners.get(type) ?? []
      list.push(cb)
      listeners.set(type, list)
    }),
    dispatchStorage: (key: string | null, newValue: string | null) => {
      for (const cb of listeners.get('storage') ?? []) {
        cb({ key, newValue } as StorageEvent)
      }
    },
  }
  return { win, store }
}

afterEach(() => {
  clearPortalQueries()
  stateStore.clear()
  vi.unstubAllGlobals()
})

describe('i18n helpers', () => {
  it('normalizes supported locales and selects matching copy', () => {
    expect(normalizeLocale('en')).toBe('en')
    expect(normalizeLocale('de')).toBe('de')
    expect(normalizeLocale('fr')).toBe('de')
    expect(normalizeLocale(undefined)).toBe('de')
    expect(pickText('de', 'Hallo', 'Hello')).toBe('Hallo')
    expect(pickText('en', 'Hallo', 'Hello')).toBe('Hello')
    expect(shellMessages.de.notificationsUnread(3)).toContain('3')
    expect(shellMessages.en.notificationsUnread(3)).toContain('3')
  })

  it('keeps DE and EN terminology dictionaries in exact key parity and translates terms', () => {
    const deKeys = Object.keys(terminology.de).sort()
    const enKeys = Object.keys(terminology.en).sort()
    expect(deKeys).toEqual(enKeys)
    expect(deKeys).toEqual([...expectedTermKeys].sort())
    for (const key of expectedTermKeys) {
      expect(translateTerm('de', key).length).toBeGreaterThan(0)
      expect(translateTerm('en', key).length).toBeGreaterThan(0)
    }
    expect(translateTerm('de', 'courseRun')).toBe('Kursdurchlauf')
    expect(translateTerm('en', 'courseRun')).toBe('Course run')
    expect(translateTerm('de', 'loading')).toBe('Wird geladen')
    expect(translateTerm('en', 'loading')).toBe('Loading')
  })

  it('formats dates and currencies for de-DE and en-GB locales', () => {
    const sampleDate = new Date('2026-03-15T12:00:00Z')
    const dateOptions: Intl.DateTimeFormatOptions = {
      day: '2-digit',
      month: '2-digit',
      year: 'numeric',
      timeZone: 'UTC',
    }
    expect(formatDateLocale(sampleDate, 'de', dateOptions)).toBe('15.03.2026')
    expect(formatDateLocale(sampleDate.toISOString(), 'en', dateOptions)).toBe('15/03/2026')
    expect(formatDateLocale(sampleDate.getTime(), 'de', dateOptions)).toBe('15.03.2026')
    expect(formatDateLocale('not-a-date', 'en', dateOptions)).toBe('')

    const deCurrency = formatCurrencyLocale(1234.5, 'EUR', 'de')
    const enCurrency = formatCurrencyLocale(1234.5, 'EUR', 'en')
    expect(deCurrency).toContain('1.234,50')
    expect(deCurrency).toContain('€')
    expect(enCurrency).toContain('1,234.50')
    expect(enCurrency).toContain('€')
    expect(formatCurrencyLocale(Number.NaN, 'EUR', 'en')).toBe('')
  })

  it('localizes route titles and navigation helpers while preserving DE defaults', () => {
    expect(routeTitle('/search')).toBe('Suche')
    expect(routeTitle('/search', 'en')).toBe('Search')
    expect(routeTitle('/courses/exchange', 'en')).toBe('Course import and export')
    expect(routeTitle('/admin/platform/support', 'en')).toBe('Support inbox')
    expect(routeTitle('/help', 'en')).toBe('Help catalogue')
    expect(routeTitle('/lti/authorize', 'en')).toBe('LTI authorisation')
    expect(routeTitle('/missing-route', 'en')).toBeUndefined()

    expect(navLabel({ label: 'Kurse', labelEn: 'Courses' }, 'de')).toBe('Kurse')
    expect(navLabel({ label: 'Kurse', labelEn: 'Courses' }, 'en')).toBe('Courses')
    expect(navLabel({ label: 'Wiki' }, 'en')).toBe('Wiki')

    const flags: Installation = { edition: 'internal', academy: false, lms: true, writable: true }
    const paths = new Set(['/', '/courses', '/companies', '/assistance', '/profile', '/settings', '/support'])

    const enLecturerNav = navigation(flags, [], paths, '/courses', false, ['lecturer'], true, 'en')
    expect(enLecturerNav[0]?.label).toBe('Workspace')
    expect(enLecturerNav[0]?.items.find((item) => item.to === '/courses')?.label).toBe('My courses')

    const enClientNav = navigation(flags, [], paths, '/companies', false, ['client'], true, 'en')
    expect(enClientNav.flatMap((g) => g.items).find((item) => item.to === '/companies')?.label).toBe(
      'My company',
    )

    expect(footerNavigation(flags, paths, '/assistance', 'en')[0]?.label).toBe('Help & Support')
    expect(hubRoutes(flags, [], paths, false, ['lecturer'], true, 'en')).toContainEqual(
      expect.objectContaining({ to: '/profile', label: 'My profile', group: 'My account' }),
    )
    expect(parentRoute('/profile/contracts', enLecturerNav, 'en')).toEqual({
      to: '/profile',
      label: 'My profile',
    })
    expect(parentRoute('/support/123', enLecturerNav, 'en')).toEqual({
      to: '/support',
      label: 'My tickets',
    })
  })

  it('persists and reads locale safely with localStorage and document.documentElement.lang', () => {
    const { win, store } = createMockWindow()
    const root = { lang: 'de' }
    vi.stubGlobal('window', win)
    vi.stubGlobal('document', { documentElement: root })

    expect(readStoredLocale()).toBeNull()
    writeStoredLocale('en')
    applyDocumentLocale('en')
    expect(store.get(LOCALE_STORAGE_KEY)).toBe('en')
    expect(readStoredLocale()).toBe('en')
    expect(root.lang).toBe('en')
  })

  it('switches uiLocale reactively with lazy EN loading and syncs across tabs via storage event', async () => {
    const { win, store } = createMockWindow()
    const root = { lang: 'de' }
    vi.stubGlobal('window', win)
    vi.stubGlobal('document', { documentElement: root })

    const { useLocale } = await import('../app/composables/useLocale')
    const first = useLocale()
    const second = useLocale()

    expect(win.addEventListener).toHaveBeenCalledTimes(1)
    expect(win.addEventListener).toHaveBeenCalledWith('storage', expect.any(Function))
    expect(first.locale.value).toBe('de')
    expect(first.uiLocale.value.code).toBe('de')
    expect(first.term('loading')).toBe('Wird geladen')

    await first.setLocale('en')
    await vi.waitFor(() => {
      expect(first.uiLocale.value.code).toBe('en')
    })
    expect(first.isEnglish.value).toBe(true)
    expect(first.term('loading')).toBe('Loading')
    expect(root.lang).toBe('en')
    expect(store.get(LOCALE_STORAGE_KEY)).toBe('en')

    // Returning to DE switches synchronously back; revisiting EN reuses the cached locale.
    await first.setLocale('de')
    expect(first.uiLocale.value.code).toBe('de')
    expect(second.term('save')).toBe('Speichern')

    // Unrelated or invalid storage events must not alter the active locale.
    win.dispatchStorage('other.key', 'en')
    win.dispatchStorage(LOCALE_STORAGE_KEY, 'fr')
    expect(first.locale.value).toBe('de')

    win.dispatchStorage(LOCALE_STORAGE_KEY, 'en')
    expect(first.locale.value).toBe('en')
    expect(first.uiLocale.value.code).toBe('en')
    expect(root.lang).toBe('en')
    expect(second.term('save')).toBe('Save')

    // Cast helper ensures AppLocale remains aligned across both calls.
    const nextLocale: AppLocale = 'de'
    win.dispatchStorage(LOCALE_STORAGE_KEY, nextLocale)
    expect(first.locale.value).toBe('de')
    expect(first.uiLocale.value.code).toBe('de')
    expect(root.lang).toBe('de')
  })

  it('sends partial theme or language patches via save_ui_preferences', async () => {
    const rpc = vi.fn(() => ({
      setHeader: vi.fn().mockReturnThis(),
      abortSignal: async () => ({
        data: { language: 'en', theme: 'dark', sidebar_collapsed: false, version: 4 },
      }),
    }))
    const client = {
      auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
      rpc,
    } as unknown as SupabaseClient
    const { win, store } = createMockWindow()
    vi.stubGlobal('window', win)
    const ctx = {
      client,
      session,
      permissions: [],
      signal: new AbortController().signal,
      academy: false,
      writable: true,
    }
    const saved = await persistUiPreferencePatch(ctx, { language: 'en' })
    expect(saved.language).toBe('en')
    expect(rpc).toHaveBeenCalledWith('save_ui_preferences', { p_patch: { language: 'en' } })
    expect(store.get(LOCALE_STORAGE_KEY)).toBe('en')
  })
})
