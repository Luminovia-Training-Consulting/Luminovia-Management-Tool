import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { persistUiPreferencePatch } from '../app/lib/account-settings'
import {
  applyDocumentLocale,
  LOCALE_STORAGE_KEY,
  normalizeLocale,
  pickText,
  readStoredLocale,
  shellMessages,
  writeStoredLocale,
} from '../app/lib/i18n'
import { clearPortalQueries } from '../app/lib/query-client'

const session = { user: { id: 'actor', email: 'actor@example.invalid' }, access_token: 'sample' } as Session

afterEach(() => {
  clearPortalQueries()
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

  it('persists and reads locale safely with localStorage and document.documentElement.lang', () => {
    const store = new Map<string, string>()
    const root = { lang: 'de' }
    vi.stubGlobal('window', {
      localStorage: {
        getItem: (key: string) => store.get(key) ?? null,
        setItem: (key: string, value: string) => {
          store.set(key, value)
        },
      },
    })
    vi.stubGlobal('document', { documentElement: root })

    expect(readStoredLocale()).toBeNull()
    writeStoredLocale('en')
    applyDocumentLocale('en')
    expect(store.get(LOCALE_STORAGE_KEY)).toBe('en')
    expect(readStoredLocale()).toBe('en')
    expect(root.lang).toBe('en')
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
    const store = new Map<string, string>()
    vi.stubGlobal('window', {
      localStorage: {
        getItem: (key: string) => store.get(key) ?? null,
        setItem: (key: string, value: string) => {
          store.set(key, value)
        },
      },
    })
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
