import type { z } from 'zod'
import {
  unifiedSearchPageSchema,
  type SearchCursor,
  type searchKinds,
} from '../../shared/search/unified-schema'
import type { ScopedRpc } from './scoped-rpc'
import { fetchPortalQuery } from './query-client'

export const categories = {
  courses: 'Kurse',
  jobs: 'Aufträge',
  files: 'Dateien',
  people: 'Personen',
  clients: 'Unternehmen',
  contracts: 'Verträge',
  chats: 'Chats',
  forum: 'Forum',
  finance: 'Finanzen',
} satisfies Record<Exclude<(typeof searchKinds)[number], 'wiki'>, string>
type Entry = z.infer<typeof unifiedSearchPageSchema>['items'][number]
export type SearchItem = Entry & { kind: keyof typeof categories }
export type SearchPage = { items: SearchItem[]; cursor: SearchCursor | null; limited: boolean }
export type Criteria = { term: string; category: string }

export function validSearch({ term, category }: Criteria) {
  const length = Array.from(term.trim()).length
  return (
    length >= 2 &&
    length <= 100 &&
    !term.includes('\0') &&
    (category === '' || Object.hasOwn(categories, category))
  )
}

function target(item: SearchItem) {
  const { kind, id, url } = item
  switch (kind) {
    case 'people':
      return '/people/' + id
    case 'files':
      return '/files#document=' + id
    case 'clients':
      return url === '/clients' ? '/clients' : '/courses'
    case 'jobs':
      return '/jobs/' + id
    case 'courses':
      return url === '/courses/' + id + '/workspace' ? url : '/courses?run=' + id
    case 'forum':
      return '/chats/forum?thread=' + id
    case 'finance':
      return '/finance'
    case 'contracts':
      return '/contracts'
    case 'chats': {
      const room = /^\/chats\?room=([\da-f-]{36})$/i.exec(url)
      if (room) return '/chat?room=' + room[1] + '&message=' + id
      if (/^\/courses\/[\da-f-]{36}\/workspace#course-chat$/i.test(url)) return url
      return '/chat'
    }
  }
}

export function mergeResults(before: readonly SearchItem[], after: readonly SearchItem[]) {
  const entries = new Map<string, SearchItem>()
  for (const page of [before, after]) for (const row of page) entries.set(row.kind + ':' + row.id, row)
  return [...entries.values()]
}

export async function searchPortal(
  rpc: ScopedRpc,
  criteria: Criteria,
  previous: SearchCursor | null = null,
): Promise<SearchPage> {
  if (!validSearch(criteria)) throw new Error('invalid_search')
  const { term, category } = criteria
  try {
    const page = unifiedSearchPageSchema.parse(
      await rpc('unified_search', {
        p_query: term.trim(),
        p_kind: category,
        p_after_kind: previous?.kind ?? null,
        p_after_id: previous?.id ?? null,
        p_after_title: previous?.title ?? null,
        p_limit: 40,
      }),
    )
    const items = page.items.filter((item): item is SearchItem => item.kind !== 'wiki')
    if (category && items.some((item) => item.kind !== category)) throw new Error('invalid_category')
    const cursor = page.has_more && items.length === page.items.length ? page.next_cursor : null
    if (
      cursor &&
      (!items.length ||
        (previous &&
          cursor.id === previous.id &&
          cursor.kind === previous.kind &&
          cursor.title === previous.title))
    )
      throw new Error('invalid_cursor')
    return { items: items.map((item) => ({ ...item, url: target(item) })), cursor, limited: false }
  } catch (error) {
    if (
      (category === '' || category === 'chats') &&
      typeof error === 'object' &&
      error !== null &&
      'code' in error &&
      error.code === '54000'
    ) {
      return { items: [], cursor: null, limited: true }
    }
    throw error
  }
}

export function cachedSearchPortal(
  userId: string,
  rpc: ScopedRpc,
  criteria: Criteria,
  previous: SearchCursor | null = null,
  signal?: AbortSignal,
): Promise<SearchPage> {
  if (!validSearch(criteria)) return Promise.reject(new Error('invalid_search'))
  const key = 'search:' + JSON.stringify([criteria.category, criteria.term.trim(), previous ?? null])
  return fetchPortalQuery({ userId, key, ttlMs: 20_000, signal }, () => searchPortal(rpc, criteria, previous))
}
