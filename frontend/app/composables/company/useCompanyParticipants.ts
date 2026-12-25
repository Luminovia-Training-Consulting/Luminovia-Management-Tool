import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { abortSignalAny } from '~/lib/abort-signal'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
import {
  assignParticipantCourses,
  classifyParticipantError,
  readAssignableCourses,
  readManagedParticipants,
  readParticipantClasses,
  removeParticipant,
  requestParticipantLink,
  setParticipantClass,
  setParticipantReference,
  type AssignableCourse,
  type ManagedParticipant,
  type ParticipantClassOption,
} from '~/lib/company-participants'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deCollator } from '~/lib/format-cache'
import { fromSelectValue, selectItem } from '~/lib/select-items'

export type CourseBucket = {
  items: AssignableCourse[]
  hasMore: boolean
  loading: boolean
  search: string
}

export type ParticipantSort = 'name_asc' | 'name_desc' | 'joined_desc' | 'class_asc'

export function useCompanyParticipants(props: { ctx: CompanyContext; company: ActiveCompany }) {
  const rows = shallowRef<ManagedParticipant[]>()
  const classes = shallowRef<ParticipantClassOption[]>([])
  const courseBuckets = shallowRef<Record<string, CourseBucket>>({})
  const selectedIds = shallowRef<string[]>([])
  const bulkClassId = ref('')
  const bulkCoursesOpen = ref(false)
  const bulkCourseSearch = ref('')
  const bulkCourses = shallowRef<AssignableCourse[]>([])
  const bulkCoursesMore = ref(false)
  const bulkCoursesLoading = ref(false)
  const bulkCoursesOffset = ref(0)
  const bulkSelectedRuns = shallowRef<string[]>([])
  const confirmBulkRemove = ref(false)
  const open = ref(false)
  const failed = ref<'unavailable' | 'denied'>()
  const search = ref('')
  const classFilter = ref('')
  const sortBy = ref<ParticipantSort>('name_asc')
  const limit = ref(25)
  const busy = ref(false)
  const notice = ref('')
  const actionError = ref('')

  const visible = computed(() => {
    const term = search.value.trim().toLocaleLowerCase('de')
    const filtered = (rows.value ?? []).filter((row) => {
      if (classFilter.value === '__none__' && row.class_id) return false
      if (classFilter.value && classFilter.value !== '__none__' && row.class_id !== classFilter.value) {
        return false
      }
      return (
        !term ||
        [row.display_name, row.luminovia_user_id, row.company_reference, row.class_name].some((value) =>
          value?.toLocaleLowerCase('de').includes(term),
        )
      )
    })
    return [...filtered].sort((a, b) => {
      switch (sortBy.value) {
        case 'name_desc':
          return deCollator.compare(b.display_name, a.display_name)
        case 'joined_desc':
          return b.joined_at.localeCompare(a.joined_at) || deCollator.compare(a.display_name, b.display_name)
        case 'class_asc':
          return (
            deCollator.compare(a.class_name ?? '', b.class_name ?? '') ||
            deCollator.compare(a.display_name, b.display_name)
          )
        default:
          return deCollator.compare(a.display_name, b.display_name)
      }
    })
  })

  watch([search, classFilter], () => {
    const visibleIds = new Set(visible.value.map((row) => row.user_id))
    const pruned = selectedIds.value.filter((id) => visibleIds.has(id))
    if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
  })

  const selectedParticipants = computed(() => {
    const idSet = new Set(selectedIds.value)
    return (rows.value ?? []).filter((row) => idSet.has(row.user_id))
  })

  function exportParticipantsCsv() {
    const targets = selectedParticipants.value.length ? selectedParticipants.value : visible.value
    if (!targets.length) return
    downloadCsv(
      `luminovia-teilnehmende-${props.company.id.slice(0, 8)}.csv`,
      ['Name', 'Interne ID', 'Klasse', 'Referenz', 'Beigetreten', 'Benutzer-ID'],
      targets.map((row) => [
        row.display_name,
        row.luminovia_user_id,
        row.class_name ?? '',
        row.company_reference ?? '',
        row.joined_at,
        row.user_id,
      ]),
    )
  }

  function exportParticipantsJson() {
    const targets = selectedParticipants.value.length ? selectedParticipants.value : visible.value
    if (!targets.length) return
    saveBlob(
      new Blob(
        [
          JSON.stringify(
            {
              company_id: props.company.id,
              exported_at: new Date().toISOString(),
              count: targets.length,
              participants: targets,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      `luminovia-teilnehmende-${props.company.id.slice(0, 8)}.json`,
    )
  }

  function toggleSelect(userId: string, checked: boolean) {
    if (checked) {
      if (!selectedIds.value.includes(userId)) selectedIds.value = [...selectedIds.value, userId]
    } else {
      selectedIds.value = selectedIds.value.filter((item) => item !== userId)
    }
  }

  function selectAllVisible() {
    selectedIds.value = visible.value.map((row) => row.user_id)
  }

  function clearSelection() {
    selectedIds.value = []
  }

  let controller: AbortController | undefined
  function getSignal() {
    controller?.abort()
    controller = new AbortController()
    return abortSignalAny([controller.signal, props.ctx.signal])
  }

  function close() {
    controller?.abort()
    open.value = false
    rows.value = undefined
    classes.value = []
    courseBuckets.value = {}
    selectedIds.value = []
    bulkClassId.value = ''
    classFilter.value = ''
    bulkCoursesOpen.value = false
    bulkCourses.value = []
    bulkSelectedRuns.value = []
    confirmBulkRemove.value = false
    search.value = ''
    notice.value = ''
    actionError.value = ''
    limit.value = 25
  }

  onScopeDispose(() => controller?.abort())

  function errorText(kind: ReturnType<typeof classifyParticipantError>) {
    if (kind === 'denied') return 'Keine Berechtigung für diese Aktion.'
    if (kind === 'conflict') return 'Der Eintrag wurde inzwischen geändert. Bitte aktualisiere die Liste.'
    if (kind === 'invalid') return 'Bitte überprüfe die Eingaben.'
    return 'Aktion konnte nicht bestätigt werden. Bitte den aktuellen Stand erneut laden.'
  }

  async function load(keepFeedback = false) {
    const signal = getSignal()
    open.value = true
    failed.value = undefined
    if (!keepFeedback) {
      notice.value = ''
      actionError.value = ''
    }
    try {
      const [result, classOptions] = await Promise.all([
        readManagedParticipants({ ...props.ctx, signal }, props.company),
        readParticipantClasses({ ...props.ctx, signal }, props.company).catch(() => []),
      ])
      if (signal.aborted) return
      rows.value = result
      classes.value = classOptions
      const validIds = new Set(result.map((row) => row.user_id))
      selectedIds.value = selectedIds.value.filter((item) => validIds.has(item))
    } catch (error) {
      if (!signal.aborted) {
        const kind = classifyParticipantError(error)
        failed.value = kind === 'denied' ? 'denied' : 'unavailable'
      }
    }
  }

  async function mutate(action: (signal: AbortSignal) => Promise<string>) {
    if (busy.value) return
    busy.value = true
    notice.value = ''
    actionError.value = ''
    const signal = getSignal()
    try {
      const message = await action(signal)
      if (signal.aborted) return
      notice.value = message
      await load(true)
    } catch (error) {
      if (signal.aborted) return
      const kind = classifyParticipantError(error)
      actionError.value = errorText(kind)
      if (kind === 'conflict') await load(true)
    } finally {
      if (!signal.aborted) busy.value = false
    }
  }

  function invite(code: string) {
    void mutate(async (signal) => {
      await requestParticipantLink({ ...props.ctx, signal }, props.company, code)
      return 'Einladung wurde übermittelt.'
    })
  }

  function updateClass(person: ManagedParticipant, classId: string | null) {
    void mutate(async (signal) => {
      await setParticipantClass({ ...props.ctx, signal }, props.company, person, classId)
      return 'Klassenzuordnung gespeichert.'
    })
  }

  function applyBulkClass() {
    const targets = [...selectedParticipants.value]
    if (!targets.length) return
    const targetClassId = bulkClassId.value || null
    void mutate(async (signal) => {
      let ok = 0
      let failedCount = 0
      for (const person of targets) {
        if (signal.aborted) return ''
        try {
          await setParticipantClass({ ...props.ctx, signal }, props.company, person, targetClassId)
          ok++
        } catch {
          failedCount++
        }
      }
      selectedIds.value = []
      if (failedCount) {
        actionError.value = `${failedCount} Klassenzuordnung(en) konnten nicht gespeichert werden.`
      }
      return `${ok} Klassenzuordnung(en) gespeichert.`
    })
  }

  async function loadBulkCourses(query = bulkCourseSearch.value, append = false) {
    const targets = selectedParticipants.value
    if (!targets.length || bulkCoursesLoading.value) return
    bulkCoursesLoading.value = true
    actionError.value = ''
    const nextOffset = append ? bulkCoursesOffset.value : 0
    const signal = abortSignalAny([controller?.signal ?? new AbortController().signal, props.ctx.signal])
    try {
      const pages = await Promise.all(
        targets.map((person) =>
          readAssignableCourses({ ...props.ctx, signal }, props.company, person.user_id, query, nextOffset),
        ),
      )
      if (signal.aborted) return
      const merged = new Map<string, AssignableCourse>()
      if (append) {
        for (const item of bulkCourses.value) merged.set(item.run_id, item)
      }
      let anyMore = false
      for (const page of pages) {
        if (page.has_more) anyMore = true
        for (const item of page.items) {
          if (!merged.has(item.run_id)) merged.set(item.run_id, item)
        }
      }
      bulkCourses.value = [...merged.values()].sort((a, b) => deCollator.compare(a.title, b.title))
      bulkCoursesMore.value = anyMore
      const step = pages.reduce((max, p) => Math.max(max, p.items.length), 0)
      bulkCoursesOffset.value = nextOffset + step
    } catch (error) {
      if (!signal.aborted) actionError.value = errorText(classifyParticipantError(error))
    } finally {
      if (!signal.aborted) bulkCoursesLoading.value = false
    }
  }

  function openBulkCourses() {
    if (!selectedParticipants.value.length) return
    bulkCoursesOpen.value = true
    bulkCourseSearch.value = ''
    bulkSelectedRuns.value = []
    bulkCourses.value = []
    bulkCoursesMore.value = false
    bulkCoursesOffset.value = 0
    void loadBulkCourses('', false)
  }

  function toggleBulkCourse(runId: string, checked: boolean) {
    if (checked) {
      if (!bulkSelectedRuns.value.includes(runId)) bulkSelectedRuns.value = [...bulkSelectedRuns.value, runId]
    } else {
      bulkSelectedRuns.value = bulkSelectedRuns.value.filter((item) => item !== runId)
    }
  }

  function applyBulkCourses() {
    const targets = [...selectedParticipants.value]
    const runIds = [...bulkSelectedRuns.value]
    if (!targets.length || !runIds.length) return
    bulkCoursesOpen.value = false
    void mutate(async (signal) => {
      let ok = 0
      let failedCount = 0
      for (const person of targets) {
        if (signal.aborted) return ''
        try {
          await assignParticipantCourses({ ...props.ctx, signal }, props.company, person.user_id, runIds)
          ok++
        } catch {
          failedCount++
        }
      }
      selectedIds.value = []
      bulkSelectedRuns.value = []
      if (failedCount) actionError.value = `${failedCount} Zuweisung(en) fehlgeschlagen.`
      return `Kurse für ${ok} Person(en) verarbeitet.`
    })
  }

  function applyBulkRemove() {
    const targets = [...selectedParticipants.value]
    confirmBulkRemove.value = false
    if (!targets.length) return
    void mutate(async (signal) => {
      let ok = 0
      let failedCount = 0
      for (const person of targets) {
        if (signal.aborted) return ''
        try {
          await removeParticipant({ ...props.ctx, signal }, props.company, person)
          ok++
        } catch {
          failedCount++
        }
      }
      selectedIds.value = []
      if (failedCount) actionError.value = `${failedCount} Person(en) konnten nicht entfernt werden.`
      return `${ok} Person(en) aus dem Unternehmen entfernt.`
    })
  }

  function updateReference(person: ManagedParticipant, reference: string | null) {
    void mutate(async (signal) => {
      await setParticipantReference({ ...props.ctx, signal }, props.company, person, reference)
      return reference ? 'Interne Referenz gespeichert.' : 'Interne Referenz entfernt.'
    })
  }

  async function loadCourses(userId: string, query: string, append: boolean) {
    const current = courseBuckets.value[userId]
    const offset = append && current ? current.items.length : 0
    courseBuckets.value = {
      ...courseBuckets.value,
      [userId]: {
        items: append && current ? current.items : [],
        hasMore: false,
        loading: true,
        search: query,
      },
    }
    actionError.value = ''
    const signal = abortSignalAny([controller?.signal ?? new AbortController().signal, props.ctx.signal])
    try {
      const page = await readAssignableCourses({ ...props.ctx, signal }, props.company, userId, query, offset)
      if (signal.aborted) return
      courseBuckets.value = {
        ...courseBuckets.value,
        [userId]: {
          items: append && current ? [...current.items, ...page.items] : page.items,
          hasMore: page.has_more,
          loading: false,
          search: query,
        },
      }
    } catch (error) {
      if (signal.aborted) return
      actionError.value = errorText(classifyParticipantError(error))
      courseBuckets.value = {
        ...courseBuckets.value,
        [userId]: {
          items: append && current ? current.items : [],
          hasMore: false,
          loading: false,
          search: query,
        },
      }
    }
  }

  function assignCourses(person: ManagedParticipant, runIds: string[]) {
    void mutate(async (signal) => {
      const result = await assignParticipantCourses(
        { ...props.ctx, signal },
        props.company,
        person.user_id,
        runIds,
      )
      const next = { ...courseBuckets.value }
      delete next[person.user_id]
      courseBuckets.value = next
      return result.enrolled.length
        ? `${result.enrolled.length} Kurs(e) zugewiesen.`
        : 'Alle ausgewählten Kurse waren bereits zugewiesen.'
    })
  }

  function removePerson(person: ManagedParticipant) {
    void mutate(async (signal) => {
      await removeParticipant({ ...props.ctx, signal }, props.company, person)
      return `${person.display_name} wurde aus dem Unternehmen entfernt.`
    })
  }

  const classFilterItems = computed(() => [
    selectItem('Alle Klassen', ''),
    selectItem('Keine Klasse', '__none__'),
    ...classes.value.map((option) => selectItem(option.name, option.id)),
  ])
  const sortItems = [
    { label: 'Name (A–Z)', value: 'name_asc' },
    { label: 'Name (Z–A)', value: 'name_desc' },
    { label: 'Neueste zuerst', value: 'joined_desc' },
    { label: 'Klasse (A–Z)', value: 'class_asc' },
  ]
  const bulkClassItems = computed(() => [
    selectItem('Keine Klasse', ''),
    ...classes.value.map((option) => selectItem(option.name, option.id)),
  ])
  function onClassFilterChange(value: unknown) {
    classFilter.value = fromSelectValue(value)
    limit.value = 25
  }
  function onSortChange(value: unknown) {
    if (value === 'name_asc' || value === 'name_desc' || value === 'joined_desc' || value === 'class_asc') {
      sortBy.value = value
    }
  }

  return {
    rows,
    classes,
    courseBuckets,
    selectedIds,
    bulkClassId,
    bulkCoursesOpen,
    bulkCourseSearch,
    bulkCourses,
    bulkCoursesMore,
    bulkCoursesLoading,
    bulkSelectedRuns,
    confirmBulkRemove,
    open,
    failed,
    search,
    classFilter,
    sortBy,
    limit,
    busy,
    notice,
    actionError,
    visible,
    classFilterItems,
    sortItems,
    bulkClassItems,
    exportParticipantsCsv,
    exportParticipantsJson,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    close,
    load,
    invite,
    updateClass,
    applyBulkClass,
    loadBulkCourses,
    openBulkCourses,
    toggleBulkCourse,
    applyBulkCourses,
    applyBulkRemove,
    updateReference,
    loadCourses,
    assignCourses,
    removePerson,
    onClassFilterChange,
    onSortChange,
  }
}
