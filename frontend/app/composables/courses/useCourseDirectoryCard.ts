import { computed, type Ref } from 'vue'
import {
  classifyCourseLifecycleSection,
  courseOfferBadge,
  courseStatus,
  courseTime,
  lifecycleSections,
  offerFilters,
  phaseFilters,
  type CourseEntry,
  type CourseFailure,
  type CourseLifecycleSection,
  type CourseSortKey,
} from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'

export interface CourseBulkMenuItem {
  key: string
  label: string
  disabled?: boolean
  destructive?: boolean
  separatorBefore?: boolean
}

export type CourseActiveFilterChip = { key: string; label: string; clear: () => void }

const statusLabels: Record<string, string> = {
  published: 'Veröffentlicht',
  draft: 'Entwurf',
  archived: 'Archiviert',
}

const sortLabels: Record<Exclude<CourseSortKey, 'date'>, string> = {
  title: 'Titel (A–Z)',
  company: 'Unternehmen (A–Z)',
  status: 'Status',
}

export function bulkNoticeColor(
  tone: 'success' | 'warning' | 'destructive',
): 'success' | 'warning' | 'error' {
  return tone === 'destructive' ? 'error' : tone
}

function sessionBounds(entry: CourseEntry): { start: string; end: string } {
  const first = entry.row.course_sessions[0]
  if (!first) return { start: '', end: '' }
  let minStart = first.starts_at
  let minStartMs = Date.parse(minStart)
  let maxEnd = first.ends_at
  let maxEndMs = Date.parse(maxEnd)
  for (const slot of entry.row.course_sessions) {
    const startMs = Date.parse(slot.starts_at)
    const endMs = Date.parse(slot.ends_at)
    if (startMs < minStartMs) {
      minStartMs = startMs
      minStart = slot.starts_at
    }
    if (endMs > maxEndMs) {
      maxEndMs = endMs
      maxEnd = slot.ends_at
    }
  }
  return {
    start: courseTime(minStart, entry.row.time_zone),
    end: courseTime(maxEnd, entry.row.time_zone),
  }
}

export function useCourseDirectoryCard(
  props: {
    filtered: CourseEntry[]
    failure?: CourseFailure
    canPlan: boolean
    templateFilter?: string
    templateFilterLabel?: string
    selectionMode?: boolean
    selectedIds?: ReadonlySet<string>
    bulkBusy?: boolean
    canBulkArchive?: boolean
    canBulkRestore?: boolean
    selectedActiveCount?: number
    selectedArchivedCount?: number
    selectedPublishableCount?: number
    selectedUnpublishableCount?: number
  },
  models: {
    search: Ref<string>
    status: Ref<string>
    offer: Ref<string>
    lecturer: Ref<string>
    company: Ref<string>
    phase: Ref<string>
    sort: Ref<CourseSortKey>
    mine: Ref<boolean>
  },
  onClearTemplate: () => void,
) {
  const selectedCount = computed(() => props.selectedIds?.size ?? 0)
  const showBulkBar = computed(
    () => !props.failure && props.canPlan && (props.selectionMode || selectedCount.value > 0),
  )

  const hasExplicitFilter = computed(
    () =>
      Boolean(models.search.value.trim()) ||
      Boolean(props.templateFilter) ||
      models.status.value !== 'all' ||
      models.offer.value !== 'all' ||
      models.lecturer.value !== 'all' ||
      models.company.value !== 'all' ||
      models.phase.value !== 'all' ||
      models.mine.value,
  )

  const groupedSections = computed(() => {
    const now = Date.now()
    const buckets: Record<CourseLifecycleSection, CourseEntry[]> = {
      draft: [],
      open: [],
      filled: [],
      past: [],
    }
    for (const entry of props.filtered) {
      buckets[classifyCourseLifecycleSection(entry.row, now)].push(entry)
    }
    const sections = lifecycleSections.map((meta) => ({
      ...meta,
      entries: buckets[meta.key],
    }))
    return hasExplicitFilter.value ? sections.filter((section) => section.entries.length > 0) : sections
  })

  const kpis = computed(() => {
    const now = Date.now()
    let published = 0
    let filled = 0
    let drafts = 0
    for (const entry of props.filtered) {
      const label = courseStatus(entry.row)
      if (label === 'Veröffentlicht') published++
      else if (label === 'Entwurf') drafts++
      if (courseOfferBadge(entry.row, now).label === 'Besetzt') filled++
    }
    return { published, filled, drafts }
  })

  const activeFilters = computed<CourseActiveFilterChip[]>(() => {
    const chips: CourseActiveFilterChip[] = []
    if (props.templateFilter) {
      chips.push({
        key: 'template',
        label: props.templateFilterLabel || `Vorlage: ${props.templateFilter.slice(0, 8)}…`,
        clear: onClearTemplate,
      })
    }
    const trimmedSearch = models.search.value.trim()
    if (trimmedSearch) {
      chips.push({
        key: 'search',
        label: `Suche: „${trimmedSearch}“`,
        clear: () => (models.search.value = ''),
      })
    }
    if (models.status.value !== 'all') {
      chips.push({
        key: 'status',
        label: `Status: ${statusLabels[models.status.value] ?? models.status.value}`,
        clear: () => (models.status.value = 'all'),
      })
    }
    if (models.offer.value !== 'all') {
      const label = offerFilters[models.offer.value as keyof typeof offerFilters] ?? models.offer.value
      chips.push({ key: 'offer', label: `Angebot: ${label}`, clear: () => (models.offer.value = 'all') })
    }
    if (models.lecturer.value !== 'all') {
      chips.push({
        key: 'lecturer',
        label: `Dozent: ${models.lecturer.value}`,
        clear: () => (models.lecturer.value = 'all'),
      })
    }
    if (models.company.value !== 'all') {
      chips.push({
        key: 'company',
        label: `Unternehmen: ${models.company.value}`,
        clear: () => (models.company.value = 'all'),
      })
    }
    if (models.phase.value !== 'all') {
      const label = phaseFilters[models.phase.value as keyof typeof phaseFilters] ?? models.phase.value
      chips.push({ key: 'phase', label: `Phase: ${label}`, clear: () => (models.phase.value = 'all') })
    }
    if (models.mine.value) {
      chips.push({ key: 'mine', label: 'Meine Kurse', clear: () => (models.mine.value = false) })
    }
    if (models.sort.value !== 'date') {
      chips.push({
        key: 'sort',
        label: `Sortierung: ${sortLabels[models.sort.value]}`,
        clear: () => (models.sort.value = 'date'),
      })
    }
    return chips
  })

  function resetFilters() {
    models.search.value = ''
    models.status.value = 'all'
    models.offer.value = 'all'
    models.lecturer.value = 'all'
    models.company.value = 'all'
    models.phase.value = 'all'
    models.mine.value = false
    models.sort.value = 'date'
    if (props.templateFilter) onClearTemplate()
  }

  function exportCoursesCsv(selectedOnly = false) {
    const now = Date.now()
    const source =
      selectedOnly && props.selectedIds?.size
        ? props.filtered.filter((entry) => props.selectedIds!.has(entry.row.id))
        : props.filtered
    const rows = source.map((entry) => {
      const { start, end } = sessionBounds(entry)
      const location = entry.row.venue?.trim() || (entry.row.delivery_type === 'online' ? 'Online' : '')
      return [
        entry.title,
        entry.row.organisations?.name ?? '',
        entry.lecturers.join(', '),
        courseStatus(entry.row),
        courseOfferBadge(entry.row, now).label,
        start,
        end,
        location,
      ]
    })
    downloadCsv(
      selectedOnly ? 'luminovia-kurse-auswahl.csv' : 'luminovia-kurse.csv',
      ['Titel', 'Unternehmen', 'Dozenten', 'Status', 'Angebotsstatus', 'Start', 'Ende', 'Ort'],
      rows,
    )
  }

  const bulkMenuItems = computed<CourseBulkMenuItem[]>(() => [
    ...(selectedCount.value > 0
      ? [
          {
            key: 'csv',
            label: `Auswahl CSV (${selectedCount.value})`,
            disabled: Boolean(props.bulkBusy),
          },
          {
            key: 'json',
            label: `Auswahl JSON (${selectedCount.value})`,
            disabled: Boolean(props.bulkBusy),
          },
        ]
      : []),
    ...((props.selectedPublishableCount ?? 0) > 0
      ? [
          {
            key: 'publish',
            label: `Veröffentlichen (${props.selectedPublishableCount ?? 0})`,
            disabled: Boolean(props.bulkBusy),
            separatorBefore: true,
          },
        ]
      : []),
    ...((props.selectedUnpublishableCount ?? 0) > 0
      ? [
          {
            key: 'unpublish',
            label: `Auf Entwurf (${props.selectedUnpublishableCount ?? 0})`,
            disabled: Boolean(props.bulkBusy),
          },
        ]
      : []),
    ...(selectedCount.value > 0
      ? [
          {
            key: 'duplicate',
            label: `Duplizieren (${selectedCount.value})`,
            disabled: Boolean(props.bulkBusy),
          },
        ]
      : []),
    ...((props.selectedActiveCount ?? 0) > 0
      ? [
          {
            key: 'archive',
            label: `Archivieren (${props.selectedActiveCount ?? 0})`,
            disabled: Boolean(props.bulkBusy || !props.canBulkArchive),
            separatorBefore: true,
          },
        ]
      : []),
    ...((props.selectedArchivedCount ?? 0) > 0
      ? [
          {
            key: 'restore',
            label: `Wiederherstellen (${props.selectedArchivedCount ?? 0})`,
            disabled: Boolean(props.bulkBusy || !props.canBulkRestore),
          },
        ]
      : []),
    ...(selectedCount.value > 0
      ? [
          {
            key: 'delete',
            label: `Endgültig löschen (${selectedCount.value > 10 ? 'max. 10' : selectedCount.value})`,
            destructive: true,
            disabled: Boolean(props.bulkBusy || selectedCount.value > 10),
            separatorBefore: true,
          },
        ]
      : []),
  ])

  return {
    selectedCount,
    showBulkBar,
    groupedSections,
    kpis,
    activeFilters,
    resetFilters,
    exportCoursesCsv,
    bulkMenuItems,
  }
}
