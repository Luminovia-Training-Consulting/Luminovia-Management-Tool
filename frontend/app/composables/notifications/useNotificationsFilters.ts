import { computed, ref } from 'vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { notificationGroups, type Inbox } from '~/lib/notifications'

export type CategoryId = 'all' | 'jobs' | 'chat' | 'forum' | 'invoices' | 'reminders' | 'events' | 'other'

export const categoryLabels: Record<CategoryId, string> = {
  all: 'Alle',
  jobs: 'Aufträge',
  chat: 'Chat',
  forum: 'Forum',
  invoices: 'Rechnungen',
  reminders: 'Erinnerungen',
  events: 'Termine',
  other: 'Sonstige',
}

export function classifyKind(kind?: string): Exclude<CategoryId, 'all'> {
  const key = (kind ?? '').toLowerCase()
  if (!key) return 'other'
  if (key.startsWith('chat')) return 'chat'
  if (key.startsWith('forum')) return 'forum'
  if (key.startsWith('invoice')) return 'invoices'
  if (
    key.startsWith('job') ||
    key.startsWith('assignment') ||
    key.startsWith('appeal') ||
    key.startsWith('claim')
  ) {
    return 'jobs'
  }
  if (key.startsWith('reminder') || key.startsWith('course') || key.startsWith('session')) return 'reminders'
  if (key.startsWith('event') || key.startsWith('calendar')) return 'events'
  return 'other'
}

type UseNotificationsFiltersOptions = {
  getInbox: () => Inbox | undefined
  getUnreadOnly: () => boolean
  getZone: () => string
  getSelectedIds: () => ReadonlySet<string>
}

export function useNotificationsFilters(options: UseNotificationsFiltersOptions) {
  const activeCategory = ref<CategoryId>('all')
  const query = ref('')

  const categories = computed(() => {
    const current = options.getInbox()
    if (!current || !current.items.length) return []
    const sourceItems = options.getUnreadOnly()
      ? current.items.filter((item) => item.read_at === null)
      : current.items
    if (!sourceItems.length) return []
    const counts = new Map<Exclude<CategoryId, 'all'>, number>()
    for (const item of sourceItems) {
      const bucket = classifyKind(item.kind)
      counts.set(bucket, (counts.get(bucket) ?? 0) + 1)
    }
    if (counts.size < 2 && activeCategory.value === 'all') return []
    const chips: { id: CategoryId; label: string; count: number }[] = [
      { id: 'all', label: categoryLabels.all, count: sourceItems.length },
    ]
    const order: Exclude<CategoryId, 'all'>[] = [
      'jobs',
      'chat',
      'forum',
      'invoices',
      'reminders',
      'events',
      'other',
    ]
    for (const id of order) {
      const count = counts.get(id)
      if (count) chips.push({ id, label: categoryLabels[id], count })
    }
    return chips
  })

  const visibleItems = computed(() => {
    const current = options.getInbox()
    if (!current) return []
    const text = query.value.trim().toLocaleLowerCase('de')
    const unreadOnly = options.getUnreadOnly()
    return current.items.filter((item) => {
      const category = classifyKind(item.kind)
      if (activeCategory.value !== 'all' && category !== activeCategory.value) return false
      if (unreadOnly && item.read_at !== null) return false
      if (!text) return true
      return (
        item.title.toLocaleLowerCase('de').includes(text) ||
        categoryLabels[category].toLocaleLowerCase('de').includes(text) ||
        (item.kind ?? '').toLocaleLowerCase('de').includes(text)
      )
    })
  })

  const unreadVisibleCount = computed(() => visibleItems.value.filter((item) => item.read_at === null).length)

  const unreadCategoryIds = computed(() => {
    const current = options.getInbox()
    if (activeCategory.value === 'all' || !current) return []
    return current.items
      .filter((item) => classifyKind(item.kind) === activeCategory.value && item.read_at === null)
      .map((item) => item.id)
  })

  const groups = computed(() => {
    const current = options.getInbox()
    if (!current) return []
    return notificationGroups(visibleItems.value, current.as_of, options.getZone())
  })

  const allLoadedSelected = computed(() => {
    const selectedIds = options.getSelectedIds()
    return visibleItems.value.length > 0 && visibleItems.value.every((item) => selectedIds.has(item.id))
  })

  const emptyMessage = computed(() =>
    query.value.trim() || activeCategory.value !== 'all'
      ? 'Keine Treffer in den geladenen Nachrichten.'
      : options.getUnreadOnly()
        ? 'Keine ungelesenen Nachrichten.'
        : 'Keine Benachrichtigungen.',
  )

  function exportTargets() {
    const selectedIds = options.getSelectedIds()
    const selected = visibleItems.value.filter((item) => selectedIds.has(item.id))
    return selected.length ? selected : visibleItems.value
  }

  function exportCsv() {
    const rows = exportTargets()
    if (!rows.length) return
    const formatter = getDateTimeFormatter('de-DE', {
      timeZone: options.getZone(),
      dateStyle: 'medium',
      timeStyle: 'short',
    })
    downloadCsv(
      'benachrichtigungen.csv',
      ['ID', 'Titel', 'Kategorie', 'Status', 'Erstellt am', 'Ziel'],
      rows.map((item) => [
        item.id,
        item.title,
        categoryLabels[classifyKind(item.kind)],
        item.read_at ? 'Gelesen' : 'Ungelesen',
        formatter.format(new Date(item.created_at)),
        'href' in item && item.href ? item.href : '',
      ]),
    )
  }

  function exportJson() {
    const rows = exportTargets()
    if (!rows.length) return
    const payload = rows.map((item) => ({
      id: item.id,
      title: item.title,
      category: categoryLabels[classifyKind(item.kind)],
      kind: item.kind ?? null,
      status: item.read_at ? 'read' : 'unread',
      read_at: item.read_at,
      created_at: item.created_at,
      href: 'href' in item && item.href ? item.href : null,
    }))
    saveBlob(
      new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
      'benachrichtigungen.json',
    )
  }

  return {
    activeCategory,
    query,
    categories,
    visibleItems,
    unreadVisibleCount,
    unreadCategoryIds,
    groups,
    allLoadedSelected,
    emptyMessage,
    exportCsv,
    exportJson,
  }
}
