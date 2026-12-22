import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { ExchangeContext } from '~/lib/course-exchange'
import {
  defaultCatalogueExportFilters,
  executeCourseCatalogueExport,
  filterCatalogueExportCandidates,
  loadCatalogueExportScope,
  type CatalogueScope,
  type CourseCatalogueExportFilters,
  type CourseCatalogueExportResult,
} from '~/lib/course-catalogue-export'
import { courseFailure, type CourseFailure } from '~/lib/course-library'

export function useCourseCatalogueExport(actor: () => string | undefined) {
  const portal = usePortal()
  const { session, permissions } = usePortalAuth()
  const config = useRuntimeConfig().public
  const open = ref(false)
  const scope = shallowRef<CatalogueScope>()
  const state = ref<'idle' | 'loading' | 'ready' | CourseFailure>('idle')
  const filters = ref<CourseCatalogueExportFilters>(defaultCatalogueExportFilters())
  const exporting = ref(false)
  const progress = shallowRef<{ current: number; total: number }>()
  const result = shallowRef<CourseCatalogueExportResult>()
  const failure = ref('')
  let controller: AbortController | undefined

  function makeContext(): ExchangeContext {
    if (!portal || !session.value) throw Object.assign(new Error('denied'), { code: '42501' })
    controller?.abort()
    controller = new AbortController()
    return {
      client: portal,
      session: session.value,
      permissions: permissions.value,
      signal: controller.signal,
      config,
    }
  }

  async function load() {
    if (!actor() || !open.value) return
    state.value = 'loading'
    failure.value = ''
    result.value = undefined
    try {
      const ctx = makeContext()
      const loaded = await loadCatalogueExportScope(ctx)
      if (ctx.signal.aborted) return
      scope.value = loaded
      filters.value = {
        ...defaultCatalogueExportFilters(),
        includeTemplates: false,
      }
      state.value = 'ready'
    } catch (error) {
      if (controller?.signal.aborted) return
      scope.value = undefined
      state.value = courseFailure(error)
    }
  }

  const matched = computed(() =>
    scope.value ? filterCatalogueExportCandidates(scope.value, filters.value) : { runs: [], templates: [] },
  )

  const matchCount = computed(() => matched.value.runs.length + matched.value.templates.length)

  function toggleRun(runId: string, checked: boolean) {
    const next = new Set(filters.value.selectedRunIds)
    if (checked) next.add(runId)
    else next.delete(runId)
    filters.value = { ...filters.value, selectedRunIds: [...next] }
  }

  function toggleTemplate(templateId: string, checked: boolean) {
    const next = new Set(filters.value.selectedTemplateIds)
    if (checked) next.add(templateId)
    else next.delete(templateId)
    filters.value = { ...filters.value, selectedTemplateIds: [...next] }
  }

  function selectAll() {
    if (!scope.value) return
    filters.value = {
      ...filters.value,
      selectedRunIds: scope.value.runs.map((run) => run.id),
      selectedTemplateIds: scope.value.role === 'lecturer' ? [] : scope.value.templates.map((tpl) => tpl.id),
    }
  }

  function clearSelection() {
    filters.value = { ...filters.value, selectedRunIds: [], selectedTemplateIds: [] }
  }

  async function exportNow() {
    if (!scope.value || exporting.value || !matchCount.value) return
    exporting.value = true
    failure.value = ''
    result.value = undefined
    progress.value = { current: 0, total: matchCount.value }
    try {
      const ctx = makeContext()
      const done = await executeCourseCatalogueExport(ctx, scope.value, filters.value, {
        onProgress: (value) => {
          progress.value = value
        },
      })
      if (!ctx.signal.aborted) result.value = done
    } catch (error) {
      if (controller?.signal.aborted) return
      const message = error instanceof Error ? error.message : ''
      if (message === 'course_json_export_empty') {
        failure.value = 'Keine exportierbaren Einträge in deiner Auswahl gefunden.'
      } else if (message === 'course_json_material_limit') {
        failure.value = 'Die Dateigröße überschreitet das zulässige Exportlimit.'
      } else if (message === 'company_export_leak') {
        failure.value = 'Der Export wurde zum Schutz interner Daten abgebrochen.'
      } else {
        failure.value = 'Export nicht abgeschlossen. Bitte prüfe die Auswahl und versuche es erneut.'
      }
    } finally {
      exporting.value = false
      progress.value = undefined
    }
  }

  watch(open, (isOpen) => {
    if (isOpen) void load()
    else {
      controller?.abort()
      progress.value = undefined
      failure.value = ''
    }
  })

  watch(
    () => [actor() ?? '', permissions.value.join(',')],
    () => {
      controller?.abort()
      scope.value = undefined
      state.value = 'idle'
      result.value = undefined
      failure.value = ''
      if (open.value) void load()
    },
  )

  onScopeDispose(() => controller?.abort())

  return {
    open,
    scope,
    state,
    filters,
    exporting,
    progress,
    result,
    failure,
    matchCount,
    matched,
    load,
    toggleRun,
    toggleTemplate,
    selectAll,
    clearSelection,
    exportNow,
  }
}
