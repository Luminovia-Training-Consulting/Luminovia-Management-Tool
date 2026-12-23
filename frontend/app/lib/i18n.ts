export type AppLocale = 'de' | 'en'

export const LOCALE_STORAGE_KEY = 'luminovia.language'

export function normalizeLocale(raw: unknown): AppLocale {
  return raw === 'en' ? 'en' : 'de'
}

export function readStoredLocale(): AppLocale | null {
  if (typeof window === 'undefined') return null
  try {
    const raw = window.localStorage.getItem(LOCALE_STORAGE_KEY)
    return raw === 'de' || raw === 'en' ? raw : null
  } catch {
    return null
  }
}

export function writeStoredLocale(locale: AppLocale): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, locale)
  } catch {
    /* Ignore storage quota or private-mode restrictions. */
  }
}

export function applyDocumentLocale(locale: AppLocale): void {
  if (typeof document === 'undefined') return
  document.documentElement.lang = locale
}

export function pickText(locale: AppLocale, de: string, en: string): string {
  return locale === 'en' ? en : de
}

export const shellMessages = {
  de: {
    notifications: 'Benachrichtigungen',
    notificationsUnread: (count: number) => `Benachrichtigungen (${count} ungelesen)`,
    accountAndSettings: 'Konto und Einstellungen',
    accountNav: 'Konto',
    myProfile: 'Mein Profil',
    myFiles: 'Meine Dateien',
    myContracts: 'Meine Verträge',
    personalSettings: 'Persönliche Einstellungen',
    settings: 'Einstellungen',
    themeLabel: 'Farbschema',
    languageLabel: 'Standardsprache',
    signOut: 'Abmelden',
  },
  en: {
    notifications: 'Notifications',
    notificationsUnread: (count: number) => `Notifications (${count} unread)`,
    accountAndSettings: 'Account and settings',
    accountNav: 'Account',
    myProfile: 'My profile',
    myFiles: 'My files',
    myContracts: 'My contracts',
    personalSettings: 'Personal settings',
    settings: 'Settings',
    themeLabel: 'Colour scheme',
    languageLabel: 'Default language',
    signOut: 'Sign out',
  },
} as const
