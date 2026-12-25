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

const deTerminology = {
  course: 'Kurs',
  courses: 'Kurse',
  courseRun: 'Kursdurchlauf',
  lecturer: 'Dozent',
  lecturers: 'Dozenten',
  participant: 'Teilnehmende',
  participants: 'Teilnehmende',
  company: 'Unternehmen',
  companies: 'Unternehmen',
  job: 'Auftrag',
  jobs: 'Aufträge',
  invoice: 'Rechnung',
  invoices: 'Rechnungen',
  draft: 'Entwurf',
  published: 'Veröffentlicht',
  confirmed: 'Bestätigt',
  archived: 'Archiviert',
  save: 'Speichern',
  cancel: 'Abbrechen',
  delete: 'Löschen',
  edit: 'Bearbeiten',
  search: 'Suchen',
  loading: 'Wird geladen',
  retry: 'Erneut versuchen',
  offline: 'Offline',
  close: 'Schließen',
  export: 'Exportieren',
  import: 'Importieren',
} as const

export type TerminologyKey = keyof typeof deTerminology

export const terminology = {
  de: deTerminology,
  en: {
    course: 'Course',
    courses: 'Courses',
    courseRun: 'Course run',
    lecturer: 'Lecturer',
    lecturers: 'Lecturers',
    participant: 'Participant',
    participants: 'Participants',
    company: 'Company',
    companies: 'Companies',
    job: 'Job',
    jobs: 'Jobs',
    invoice: 'Invoice',
    invoices: 'Invoices',
    draft: 'Draft',
    published: 'Published',
    confirmed: 'Confirmed',
    archived: 'Archived',
    save: 'Save',
    cancel: 'Cancel',
    delete: 'Delete',
    edit: 'Edit',
    search: 'Search',
    loading: 'Loading',
    retry: 'Retry',
    offline: 'Offline',
    close: 'Close',
    export: 'Export',
    import: 'Import',
  } as const satisfies Record<TerminologyKey, string>,
} as const

export function translateTerm(locale: AppLocale, key: TerminologyKey): string {
  return terminology[locale][key]
}

export function formatDateLocale(
  value: Date | string | number,
  locale: AppLocale,
  options?: Intl.DateTimeFormatOptions,
): string {
  const date = value instanceof Date ? value : new Date(value)
  if (Number.isNaN(date.getTime())) return ''
  return new Intl.DateTimeFormat(locale === 'en' ? 'en-GB' : 'de-DE', options).format(date)
}

export function formatCurrencyLocale(amount: number, currency: string, locale: AppLocale): string {
  if (!Number.isFinite(amount)) return ''
  return new Intl.NumberFormat(locale === 'en' ? 'en-GB' : 'de-DE', {
    style: 'currency',
    currency,
  }).format(amount)
}
