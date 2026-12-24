export type GuideArea =
  | 'access'
  | 'courses'
  | 'communication'
  | 'finance'
  | 'administration'
  | 'integrations'
  | 'portal'

/** Bilingual authored content for a known portal destination. */
export type GuideModule = {
  id: string
  path: string
  area?: GuideArea
  title: { de: string; en: string }
  summary: { de: string; en: string }
  steps: { de: string[]; en: string[] }
  problem: { de: string; en: string }
  resolution: { de: string[]; en: string[] }
  keywords: string[]
}

/** Select German language variants; all other language tags use the authored English fallback. */
export function guideText<T>(value: { de: T; en: T }, language: string): T {
  return language.toLowerCase().startsWith('de') ? value.de : value.en
}

export type HelpCatalogue = {
  modules: GuideModule[]
  recovery: {
    title: { de: string; en: string }
    body: { de: string; en: string }
    topic: string
  }[]
}

const jsonCache = new Map<string, Promise<unknown>>()

export function fetchHelpJson<T>(url: string): Promise<T> {
  const existing = jsonCache.get(url)
  if (existing) return existing as Promise<T>
  const promise = fetch(url, { credentials: 'same-origin' })
    .then((response) => {
      if (!response.ok) throw new Error(`help_catalog_${response.status}`)
      return response.json() as Promise<T>
    })
    .catch((error: unknown) => {
      jsonCache.delete(url)
      throw error
    })
  jsonCache.set(url, promise)
  return promise
}

export function loadHelpCatalogue(edition: 'internal' | 'academy'): Promise<HelpCatalogue> {
  return fetchHelpJson<HelpCatalogue>(
    edition === 'internal' ? '/help-catalogs/catalog.json' : '/help-catalogs/academy-catalog.json',
  )
}

export function loadLmsHelpGuides(): Promise<GuideModule[]> {
  return fetchHelpJson<GuideModule[]>('/help-catalogs/lms-catalog.json')
}
