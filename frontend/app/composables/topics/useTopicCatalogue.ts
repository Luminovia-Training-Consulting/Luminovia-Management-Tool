import { computed, ref, shallowRef, watch } from 'vue'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { deletionAccess } from '~/lib/entity-removal'
import { readTopics } from '~/lib/profile'
import { invalidateDomainQueries } from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'
import { selectItem } from '~/lib/select-items'
import {
  archiveTopic,
  catalogue,
  exportTopics,
  saveTopic,
  topicDraft,
  topicError,
  topicLabels,
  type TaxonomyTopic,
} from '~/lib/topics'
import { abortSignalAny } from '~/lib/abort-signal'

export type TopicHierarchyFilter = 'all' | 'root' | 'child'
export type TopicUsageFilter = 'all' | 'used' | 'unused'
export type TopicSortOption = 'name-asc' | 'name-desc' | 'kind' | 'courses' | 'status'
export type TopicBulkAction = 'archive' | 'restore' | null

export interface TopicCatalogueProps {
  ctx: AdminContext
}

export function useTopicCatalogue(props: TopicCatalogueProps) {
  const assigningTopics = shallowRef<readonly TaxonomyTopic[]>([])
  const canAssign = computed(
    () =>
      props.ctx.permissions.includes('users.manage') &&
      props.ctx.permissions.includes('qualifications.verify') &&
      props.ctx.permissions.includes('users.roles.manage') &&
      props.ctx.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management'),
  )
  const canDelete = ref(false)
  const deleting = shallowRef<TaxonomyTopic>()
  const deleteQueue = shallowRef<TaxonomyTopic[]>([])
  const deleteTotal = ref(0)
  const deleteDone = ref(0)
  const filterOpen = ref(false)
  const copiedId = ref('')
  let advancingDelete = false
  const activeDeleteTarget = computed(() => deleteQueue.value[0] ?? deleting.value)

  watch(
    () => props.ctx,
    (ctx) => {
      canDelete.value = false
      void deletionAccess(ctx)
        .then((access) => {
          if (!ctx.signal.aborted) canDelete.value = access.can_admin && access.kinds.includes('topic')
        })
        .catch(() => {})
    },
    { immediate: true },
  )

  const manage = computed(() => props.ctx.permissions.includes('taxonomy.manage'))
  const search = ref('')
  const kind = ref('')
  const hierarchy = ref<TopicHierarchyFilter>('all')
  const usage = ref<TopicUsageFilter>('all')
  const sortBy = ref<TopicSortOption>('name-asc')
  const archived = ref(false)
  const retry = ref(0)
  const limit = ref(30)

  const popoverFilterCount = computed(() => {
    let count = 0
    if (kind.value) count++
    if (hierarchy.value !== 'all') count++
    if (usage.value !== 'all') count++
    if (sortBy.value !== 'name-asc') count++
    if (archived.value) count++
    return count
  })

  const baseItems = shallowRef<TaxonomyTopic[]>([])
  const baseArchived = ref<boolean | null>(null)
  const baseComplete = ref(false)
  const items = shallowRef<TaxonomyTopic[]>([])
  const state = ref<'loading' | 'unavailable' | 'denied' | 'ready'>('loading')
  const refreshing = ref(false)
  const parents = shallowRef<Awaited<ReturnType<typeof readTopics>>>([])
  const selected = shallowRef<TaxonomyTopic>()
  const draft = ref(topicDraft())
  const open = ref(false)
  const archive = ref(false)
  const busy = ref(false)
  const notice = ref('')
  const warning = ref('')
  const selectedIds = shallowRef<string[]>([])
  const lastSelectedId = ref('')
  let nextShiftKey = false
  const confirmBulk = ref<TopicBulkAction>(null)

  const parentNames = computed(() => {
    const map = new Map<string, string>()
    for (const row of baseItems.value) map.set(row.id, row.label_de)
    for (const row of items.value) map.set(row.id, row.label_de)
    for (const row of parents.value) map.set(row.id, row.label_de)
    return map
  })
  const kindFilterItems = [
    selectItem('Alle Arten', ''),
    ...Object.entries(topicLabels).map(([value, label]) => selectItem(label, value)),
  ]
  const kindItems = Object.entries(topicLabels).map(([value, label]) => selectItem(label, value))
  const hierarchyFilterItems = [
    selectItem('Alle Ebenen', 'all'),
    selectItem('Nur Hauptthemen', 'root'),
    selectItem('Nur Unterthemen', 'child'),
  ]
  const usageFilterItems = [
    selectItem('Alle Verwendungen', 'all'),
    selectItem('Mit Kursen', 'used'),
    selectItem('Ohne Kurse', 'unused'),
  ]
  const sortFilterItems = [
    selectItem('Name (A–Z)', 'name-asc'),
    selectItem('Name (Z–A)', 'name-desc'),
    selectItem('Art', 'kind'),
    selectItem('Meiste Kurse', 'courses'),
    selectItem('Status', 'status'),
  ]
  const parentItems = computed(() => [
    selectItem('Kein Eintrag', ''),
    ...parents.value
      .filter((p) => p.id !== selected.value?.id && (!p.archived_at || p.id === selected.value?.parent_id))
      .map((p) => selectItem(p.label_de, p.id)),
  ])

  function parentLabel(parentId: string | null): string {
    if (!parentId) return ''
    return parentNames.value.get(parentId) ?? 'Übergeordnetes Thema'
  }

  const displayedItems = computed(() => {
    const filtered = items.value.filter((row) => {
      if (hierarchy.value === 'root' && row.parent_id) return false
      if (hierarchy.value === 'child' && !row.parent_id) return false
      if (usage.value === 'used' && !row.related_courses.length) return false
      if (usage.value === 'unused' && row.related_courses.length > 0) return false
      return true
    })
    const sorted = [...filtered]
    sorted.sort((a, b) => {
      if (sortBy.value === 'name-desc') return b.label_de.localeCompare(a.label_de, 'de')
      if (sortBy.value === 'kind')
        return (
          topicLabels[a.kind].localeCompare(topicLabels[b.kind], 'de') ||
          a.label_de.localeCompare(b.label_de, 'de')
        )
      if (sortBy.value === 'courses')
        return (
          b.related_courses.length - a.related_courses.length || a.label_de.localeCompare(b.label_de, 'de')
        )
      if (sortBy.value === 'status') {
        const aArch = a.archived_at ? 1 : 0
        const bArch = b.archived_at ? 1 : 0
        return aArch - bArch || a.label_de.localeCompare(b.label_de, 'de')
      }
      return a.label_de.localeCompare(b.label_de, 'de')
    })
    return sorted
  })

  const selectedTopics = computed(() => {
    const idSet = new Set(selectedIds.value)
    return displayedItems.value.filter((row) => idSet.has(row.id))
  })
  const selectedActiveItems = computed(() => selectedTopics.value.filter((row) => !row.archived_at))
  const selectedArchivedItems = computed(() => selectedTopics.value.filter((row) => Boolean(row.archived_at)))

  const activeFilters = computed(() => {
    const pills: Array<{ key: string; label: string; clear: () => void }> = []
    if (search.value.trim()) {
      pills.push({ key: 'search', label: `Suche: ${search.value.trim()}`, clear: () => (search.value = '') })
    }
    if (kind.value) {
      pills.push({
        key: 'kind',
        label: `Art: ${topicLabels[kind.value as keyof typeof topicLabels] ?? kind.value}`,
        clear: () => (kind.value = ''),
      })
    }
    if (hierarchy.value !== 'all') {
      pills.push({
        key: 'hierarchy',
        label: hierarchy.value === 'root' ? 'Nur Hauptthemen' : 'Nur Unterthemen',
        clear: () => (hierarchy.value = 'all'),
      })
    }
    if (usage.value !== 'all') {
      pills.push({
        key: 'usage',
        label: usage.value === 'used' ? 'Mit Kursen' : 'Ohne Kurse',
        clear: () => (usage.value = 'all'),
      })
    }
    if (sortBy.value !== 'name-asc') {
      const labels: Record<string, string> = {
        'name-desc': 'Name Z–A',
        kind: 'Art',
        courses: 'Meiste Kurse',
        status: 'Status',
      }
      pills.push({
        key: 'sort',
        label: `Sortierung: ${labels[sortBy.value] ?? sortBy.value}`,
        clear: () => (sortBy.value = 'name-asc'),
      })
    }
    return pills
  })

  function resetAllFilters() {
    search.value = ''
    kind.value = ''
    hierarchy.value = 'all'
    usage.value = 'all'
    sortBy.value = 'name-asc'
    limit.value = 30
  }

  watch(displayedItems, (visible) => {
    const ids = new Set(visible.map((row) => row.id))
    const pruned = selectedIds.value.filter((id) => ids.has(id))
    if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
  })

  function startBulkDelete() {
    if (!canDelete.value || !selectedIds.value.length || busy.value) return
    const targets = selectedTopics.value
    if (!targets.length) return
    notice.value = ''
    warning.value = ''
    deleting.value = undefined
    deleteTotal.value = targets.length
    deleteDone.value = 0
    advancingDelete = false
    deleteQueue.value = targets
  }

  function startSingleDelete(item: TaxonomyTopic) {
    deleteQueue.value = []
    deleting.value = item
  }

  function finishDeleteQueue(finished: number) {
    deleteQueue.value = []
    deleteTotal.value = 0
    deleteDone.value = 0
    deleting.value = undefined
    advancingDelete = false
    if (finished > 0) {
      invalidateDomainQueries('taxonomy:')
      selectedIds.value = []
      lastSelectedId.value = ''
      notice.value = finished === 1 ? 'Thema endgültig gelöscht.' : `${finished} Themen endgültig gelöscht.`
      retry.value++
    }
  }

  function skipDeleteQueue() {
    if (!deleteQueue.value.length) return
    advancingDelete = false
    const rest = deleteQueue.value.slice(1)
    if (!rest.length) {
      finishDeleteQueue(deleteDone.value)
    } else {
      deleteQueue.value = rest
    }
  }

  function onTopicDeleted() {
    if (deleteQueue.value.length) {
      const current = deleteQueue.value[0]
      advancingDelete = true
      deleteDone.value++
      if (current) selectedIds.value = selectedIds.value.filter((id) => id !== current.id)
      const rest = deleteQueue.value.slice(1)
      if (!rest.length) {
        finishDeleteQueue(deleteDone.value)
      } else {
        deleteQueue.value = rest
      }
      return
    }
    deleting.value = undefined
    invalidateDomainQueries('taxonomy:')
    selectedIds.value = []
    lastSelectedId.value = ''
    notice.value = 'Thema endgültig gelöscht.'
    retry.value++
  }

  function onDeleteDialogOpen(value: boolean) {
    if (value) return
    if (advancingDelete) {
      advancingDelete = false
      return
    }
    if (deleteQueue.value.length) {
      finishDeleteQueue(deleteDone.value)
    } else {
      deleting.value = undefined
    }
  }

  function filterLocally(rows: readonly TaxonomyTopic[], term: string, topicKind: string) {
    const needle = term.trim().toLocaleLowerCase('de')
    return rows.filter((row) => {
      if (topicKind && row.kind !== topicKind) return false
      if (!needle) return true
      return [row.label_de, row.label_en, ...row.aliases, row.description_de, row.description_en].some(
        (text) => text.toLocaleLowerCase('de').includes(needle),
      )
    })
  }

  watch(
    [archived, retry],
    (_, __, cleanup) => {
      const cancel = new AbortController()
      const ctx = { ...props.ctx, signal: abortSignalAny([cancel.signal, props.ctx.signal]) }
      baseComplete.value = false
      baseArchived.value = null
      selectedIds.value = []
      lastSelectedId.value = ''
      limit.value = 30
      const keepStale = items.value.length > 0
      if (keepStale) refreshing.value = true
      else state.value = 'loading'
      void (async () => {
        try {
          const rows = await catalogue(ctx, search.value, kind.value, archived.value)
          if (ctx.signal.aborted) return
          if (!search.value.trim() && !kind.value) {
            baseItems.value = rows
            baseArchived.value = archived.value
            baseComplete.value = rows.length < 500
          }
          items.value = rows
          state.value = 'ready'
        } catch (error) {
          if (!ctx.signal.aborted) {
            if (keepStale) {
              warning.value = 'Aktualisierung fehlgeschlagen. Bestehende Einträge bleiben sichtbar.'
              state.value = 'ready'
            } else {
              state.value = adminFailure(error)
            }
          }
        } finally {
          if (!ctx.signal.aborted) refreshing.value = false
        }
      })()
      cleanup(() => cancel.abort())
    },
    { immediate: true },
  )

  watch([search, kind], (_, __, cleanup) => {
    limit.value = 30
    selectedIds.value = []
    lastSelectedId.value = ''
    if (baseComplete.value && baseArchived.value === archived.value) {
      items.value = filterLocally(baseItems.value, search.value, kind.value)
      state.value = 'ready'
      return
    }
    const cancel = new AbortController()
    const ctx = { ...props.ctx, signal: abortSignalAny([cancel.signal, props.ctx.signal]) }
    const keepStale = items.value.length > 0
    if (keepStale) refreshing.value = true
    else state.value = 'loading'
    const timer = setTimeout(
      async () => {
        try {
          const rows = await catalogue(ctx, search.value, kind.value, archived.value)
          if (ctx.signal.aborted) return
          if (!search.value.trim() && !kind.value) {
            baseItems.value = rows
            baseArchived.value = archived.value
            baseComplete.value = rows.length < 500
          }
          items.value = rows
          state.value = 'ready'
        } catch (error) {
          if (!ctx.signal.aborted) {
            if (keepStale) {
              warning.value = 'Suche fehlgeschlagen. Bestehende Einträge bleiben sichtbar.'
              state.value = 'ready'
            } else {
              state.value = adminFailure(error)
            }
          }
        } finally {
          if (!ctx.signal.aborted) refreshing.value = false
        }
      },
      search.value ? 240 : 0,
    )
    cleanup(() => {
      cancel.abort()
      clearTimeout(timer)
    })
  })

  function setNextShiftKey(value: boolean) {
    nextShiftKey = value
  }

  function toggleSelect(id: string, checked: boolean) {
    const useShift = nextShiftKey
    nextShiftKey = false
    if (useShift && lastSelectedId.value && lastSelectedId.value !== id) {
      const ordered = displayedItems.value.map((item) => item.id)
      const startIdx = ordered.indexOf(lastSelectedId.value)
      const endIdx = ordered.indexOf(id)
      if (startIdx >= 0 && endIdx >= 0) {
        const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
        const next = new Set(selectedIds.value)
        for (let i = from; i <= to; i++) {
          const rangeId = ordered[i]
          if (!rangeId) continue
          if (checked) next.add(rangeId)
          else next.delete(rangeId)
        }
        selectedIds.value = [...next]
        lastSelectedId.value = id
        return
      }
    }
    if (checked) {
      if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
    } else {
      selectedIds.value = selectedIds.value.filter((item) => item !== id)
    }
    lastSelectedId.value = id
  }

  function selectAllVisible() {
    selectedIds.value = displayedItems.value.map((item) => item.id)
  }
  function clearSelection() {
    selectedIds.value = []
    lastSelectedId.value = ''
  }

  function exportTopicsCsv(selectedOnly = false) {
    const source = selectedOnly ? selectedTopics.value : displayedItems.value
    if (!source.length) return
    downloadCsv(
      selectedOnly ? 'luminovia-themen-auswahl.csv' : 'luminovia-themen.csv',
      [
        'Name (DE)',
        'Name (EN)',
        'Art',
        'Übergeordnet',
        'Verknüpfte Kurse',
        'Aliasse',
        'Status',
        'Beschreibung (DE)',
      ],
      source.map((item) => [
        item.label_de,
        item.label_en,
        topicLabels[item.kind],
        parentLabel(item.parent_id),
        item.related_courses.map((course) => course.title).join(', '),
        item.aliases.join(', '),
        item.archived_at ? 'Archiviert' : 'Aktiv',
        item.description_de,
      ]),
    )
  }

  async function exportSelectedJson() {
    if (!selectedTopics.value.length || busy.value) return
    busy.value = true
    warning.value = ''
    try {
      await exportTopics(props.ctx, selectedTopics.value, 0)
      notice.value = `${selectedTopics.value.length} Eintrag/Einträge als JSON exportiert.`
    } catch (e) {
      warning.value = topicError(e)
    } finally {
      busy.value = false
    }
  }

  async function runBulkArchive() {
    const mode = confirmBulk.value
    confirmBulk.value = null
    if (!mode || busy.value || !manage.value) return
    const wantArchived = mode === 'archive'
    const targets = wantArchived ? selectedActiveItems.value : selectedArchivedItems.value
    if (!targets.length) {
      notice.value = wantArchived
        ? 'Keine aktiven Einträge ausgewählt.'
        : 'Keine archivierten Einträge ausgewählt.'
      return
    }
    busy.value = true
    notice.value = ''
    warning.value = ''
    let ok = 0
    let failed = 0
    try {
      for (const row of targets) {
        if (props.ctx.signal.aborted) return
        try {
          await scopedRpc(props.ctx, 'set_taxonomy_topic_archived', {
            p_id: row.id,
            p_version: row.version,
            p_archived: wantArchived,
          })
          ok++
        } catch {
          failed++
        }
      }
      invalidateDomainQueries('taxonomy:')
      selectedIds.value = []
      lastSelectedId.value = ''
      notice.value = failed
        ? `${ok} Eintrag/Einträge geändert, ${failed} fehlgeschlagen.`
        : wantArchived
          ? `${ok} Eintrag/Einträge archiviert.`
          : `${ok} Eintrag/Einträge wiederhergestellt.`
      retry.value++
    } finally {
      busy.value = false
    }
  }

  async function show(row?: TaxonomyTopic, toggle = false) {
    if (busy.value) return
    notice.value = ''
    warning.value = ''
    busy.value = true
    try {
      if (!toggle) {
        draft.value = topicDraft(row)
        parents.value = await readTopics(props.ctx.client, props.ctx.session, props.ctx.signal, true)
      }
      selected.value = row
      archive.value = toggle
      open.value = true
    } catch (e) {
      notice.value = topicError(e)
    } finally {
      busy.value = false
    }
  }

  async function duplicateTopic(row: TaxonomyTopic) {
    if (busy.value) return
    notice.value = ''
    warning.value = ''
    busy.value = true
    try {
      const base = topicDraft(row)
      draft.value = {
        ...base,
        label_de: `${base.label_de} (Kopie)`.slice(0, 120),
        label_en: `${base.label_en} (Copy)`.slice(0, 120),
      }
      parents.value = await readTopics(props.ctx.client, props.ctx.session, props.ctx.signal, true)
      selected.value = undefined
      archive.value = false
      open.value = true
    } catch (e) {
      notice.value = topicError(e)
    } finally {
      busy.value = false
    }
  }

  async function copyTopicId(id: string) {
    try {
      await navigator.clipboard.writeText(id)
      copiedId.value = id
      setTimeout(() => {
        if (copiedId.value === id) copiedId.value = ''
      }, 2000)
    } catch {
      copiedId.value = ''
    }
  }

  async function submit() {
    if (busy.value) return
    busy.value = true
    warning.value = ''
    try {
      if (archive.value && selected.value) await archiveTopic(props.ctx, selected.value)
      else await saveTopic(props.ctx, selected.value, draft.value)
      open.value = false
      notice.value = 'Änderung gespeichert.'
      invalidateDomainQueries('taxonomy:')
      retry.value++
    } catch (e) {
      warning.value = topicError(e)
    } finally {
      busy.value = false
    }
  }

  return {
    assigningTopics,
    canAssign,
    canDelete,
    deleteQueue,
    deleteTotal,
    deleteDone,
    filterOpen,
    copiedId,
    activeDeleteTarget,
    manage,
    search,
    kind,
    hierarchy,
    usage,
    sortBy,
    archived,
    retry,
    limit,
    popoverFilterCount,
    items,
    state,
    refreshing,
    selected,
    draft,
    open,
    archive,
    busy,
    notice,
    warning,
    selectedIds,
    confirmBulk,
    kindFilterItems,
    kindItems,
    hierarchyFilterItems,
    usageFilterItems,
    sortFilterItems,
    parentItems,
    parentLabel,
    displayedItems,
    selectedActiveItems,
    selectedArchivedItems,
    activeFilters,
    resetAllFilters,
    startBulkDelete,
    startSingleDelete,
    skipDeleteQueue,
    onTopicDeleted,
    onDeleteDialogOpen,
    setNextShiftKey,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    exportTopicsCsv,
    exportSelectedJson,
    runBulkArchive,
    show,
    duplicateTopic,
    copyTopicId,
    submit,
  }
}
