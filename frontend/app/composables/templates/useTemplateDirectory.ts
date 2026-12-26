import { useRuntimeConfig } from '#app'
import type { SupabaseClient } from '@supabase/supabase-js'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { abortSignalAny } from '~/lib/abort-signal'
import { membershipCompanies } from '~/lib/company-contracts'
import { companyLimit } from '~/lib/company-directory'
import { canManageTemplates, mayPlan, planCompanies } from '~/lib/course-planning'
import { downloadCsv } from '~/lib/csv-export'
import { deletionAccess, formatDeletionFailure, type DeletionFailure } from '~/lib/entity-removal'
import { deCollator } from '~/lib/format-cache'
import { sessionRequest } from '~/lib/order-request'
import { fetchPortalQuery, invalidateDomainQueries } from '~/lib/query-client'
import { portableExport, saveJson } from '~/lib/exchange-export'
import { scopedRpc } from '~/lib/scoped-rpc'
import type { JsonValue } from '../../../shared/generated/rust'
import {
  deleteFilterPreset,
  loadFilterPresets,
  saveFilterPreset,
  type FilterPreset,
} from '~/lib/saved-presets'
import {
  readTemplates,
  templateLimit,
  templateName,
  type CourseTemplate,
  type TemplateContext,
} from '~/lib/template-library'
import {
  confirmTemplate,
  mayReview,
  resumeTemplate,
  reviewTemplate,
  templateAttempt,
  templateFailure,
  templateOperations,
  type TemplateAccess,
  type TemplateAttempt,
  type TemplatePlan,
  type TemplateReceipt,
} from '~/lib/template-removal'

const explanations: Record<DeletionFailure, string> = {
  denied: 'Für diese Vorlage fehlt die Löschberechtigung oder die Vorlage ist noch in Verwendung.',
  session: 'Die Anmeldung hat sich geändert. Bitte melde dich erneut an.',
  changed: 'Die Vorschau ist abgelaufen oder der Löschumfang hat sich geändert. Prüfe die Vorlage erneut.',
  misconfigured:
    'Der Löschdienst ist falsch konfiguriert oder der Endpunkt wurde nicht gefunden (HTTP 404/405).',
  invalid_response: 'Die Antwort des Löschdienstes entspricht nicht dem erwarteten Format.',
  unavailable: 'Der Löschdienst ist momentan nicht verfügbar.',
}

export type BulkTemplateDeleteItem = {
  row: CourseTemplate
  plan?: TemplatePlan
  linkedCount: number
  status: 'pending' | 'blocked' | 'deleted' | 'denied' | 'failed'
}

export type TemplateStatusFilter = 'all' | 'active' | 'archived'
export type TemplateExamFilter = 'all' | 'required' | 'optional'
export type TemplateSortBy = 'title' | 'status' | 'owner'

export type TemplateFilterPreset = {
  search: string
  status: TemplateStatusFilter
  exam: TemplateExamFilter
  owner: string
  sort: TemplateSortBy
}

export type TemplateArchiveConfirm = {
  targets: CourseTemplate[]
  archived: boolean
}

export type TemplateFilterChip = {
  key: string
  label: string
  clear: () => void
}

/** Manages course template listing, filtering, selection, duplication, and guarded deletion workflows. */
export function useTemplateDirectory(initialSearch?: () => string) {
  const client = usePortal()
  const config = useRuntimeConfig().public
  const { session, permissions } = usePortalAuth()
  const { roles } = useSessionRoles(() => !mayPlan(permissions.value))
  const editor = ref<'new' | 'edit' | 'single' | 'series'>()
  const search = ref('')
  const rows = shallowRef<CourseTemplate[]>([])
  const more = ref(false)
  const loading = ref(false)
  const refreshing = ref(false)
  const exporting = ref(false)
  const listFailure = ref<'denied' | 'unavailable'>()
  const selected = shallowRef<CourseTemplate>()
  const authority = shallowRef<TemplateAccess>()
  const pending = shallowRef<TemplateReceipt[]>([])
  const uncertain = shallowRef<TemplateAttempt>()
  const reviewing = ref(false)
  const checking = ref(false)
  const saving = ref(false)
  const duplicating = ref(false)
  const acknowledged = ref(false)
  const confirmation = ref('')
  const plan = shallowRef<TemplatePlan>()
  const linked = shallowRef<{ id: string }[]>([])
  const reviewError = ref('')
  const operationError = ref('')
  const success = ref('')
  const accessError = ref('')
  const retry = ref(0)
  const owners = shallowRef<ReadonlyMap<string, string>>(new Map())
  let usedInitialSearch = false
  let preserveOnReload = false
  let activeScopeKey = ''
  let context: TemplateContext | undefined
  let previewRequest: AbortController | undefined
  let duplicateRequest: AbortController | undefined
  onScopeDispose(() => duplicateRequest?.abort())

  const canPlan = computed(() => mayPlan(permissions.value))
  const canManage = computed(() => canManageTemplates(permissions.value, roles.value))
  const isAdmin = computed(
    () =>
      Boolean(authority.value?.can_admin) || roles.value.includes('admin') || roles.value.includes('owner'),
  )
  const canBulkManage = computed(() => isAdmin.value || canPlan.value || canManage.value)

  const visible = computed(() => {
    const term = search.value.trim().toLocaleLowerCase('de')
    return rows.value
      .filter((row) => {
        if (!term) return true
        const ownerLabel = row.owner_organisation_id
          ? (owners.value.get(row.owner_organisation_id) ?? 'Unternehmen')
          : 'Plattform'
        return (
          templateName(row).toLocaleLowerCase('de').includes(term) ||
          (row.description ?? '').toLocaleLowerCase('de').includes(term) ||
          ownerLabel.toLocaleLowerCase('de').includes(term)
        )
      })
      .sort((a, b) => deCollator.compare(templateName(a), templateName(b)))
  })
  const listItems = computed(() => visible.value.map((row) => ({ row, removable: removable(row) })))
  const canShowActions = computed(() => {
    if (reviewing.value || uncertain.value || pending.value.some((op) => op.id === selected.value?.id)) {
      return false
    }
    if (canPlan.value) return true
    if (!canManage.value) return false
    const ownerId = selected.value?.owner_organisation_id
    return Boolean(ownerId && (owners.value.size === 0 || owners.value.has(ownerId)))
  })

  function saved() {
    invalidateDomainQueries('course-', 'templates:', 'dashboard')
    preserveOnReload = true
    success.value = 'Vorlage gespeichert.'
    retry.value++
  }
  function cancelReview() {
    previewRequest?.abort()
    reviewing.value = checking.value = acknowledged.value = false
    confirmation.value = reviewError.value = ''
    plan.value = undefined
    linked.value = []
  }
  function select(row?: CourseTemplate) {
    cancelReview()
    selected.value = row
  }
  async function load(replace = false, force = false) {
    const ctx = context
    if (!ctx || loading.value || refreshing.value) return
    const isInitialRefresh = replace && rows.value.length > 0
    if (isInitialRefresh) refreshing.value = true
    else loading.value = true
    listFailure.value = undefined
    try {
      const batch = replace
        ? await fetchPortalQuery(
            {
              userId: ctx.session.user.id,
              key: 'templates:list:first',
              ttlMs: 15_000,
              force,
              signal: ctx.signal,
            },
            (signal) => readTemplates({ ...ctx, signal }, undefined),
          )
        : await readTemplates(ctx, rows.value.at(-1)?.id)
      if (ctx.signal.aborted) return
      rows.value = replace ? batch : [...rows.value, ...batch]
      more.value = batch.length === templateLimit
    } catch (error) {
      if (ctx.signal.aborted) return
      const reason = templateFailure(error)
      const kind = reason === 'denied' || reason === 'session' ? 'denied' : 'unavailable'
      if (isInitialRefresh && kind === 'unavailable') {
        operationError.value = 'Aktualisierung fehlgeschlagen. Bestehende Vorlagen bleiben sichtbar.'
        return
      }
      listFailure.value = kind
      if (kind === 'denied') {
        select()
        rows.value = []
        more.value = false
      }
    } finally {
      if (context === ctx && !ctx.signal.aborted) {
        loading.value = false
        refreshing.value = false
      }
    }
  }
  async function loadOwners(ctx: TemplateContext) {
    try {
      const names = new Map<string, string>()
      if (mayPlan(permissions.value)) {
        let after: string | undefined
        for (let page = 0; page < 8; page++) {
          const batch = await planCompanies({ ...ctx, permissions: permissions.value }, after)
          for (const company of batch) names.set(company.id, company.name)
          if (batch.length < companyLimit) break
          after = batch.at(-1)?.id
        }
      } else if (roles.value.includes('client')) {
        const companies = await membershipCompanies({ ...ctx, permissions: permissions.value })
        for (const company of companies) names.set(company.id, company.name)
      } else {
        return
      }
      if (!ctx.signal.aborted) owners.value = names
    } catch {
      // Owner names are decorative; rows fall back to the generic company badge.
    }
  }
  async function loadAuthority(ctx: TemplateContext, explicit = false) {
    try {
      const access = await deletionAccess(ctx)
      if (ctx.signal.aborted) return
      if (!access.kinds.includes('course_template')) return
      const operations = await templateOperations(ctx)
      if (!ctx.signal.aborted) {
        authority.value = access
        pending.value = operations
        accessError.value = ''
      }
    } catch (error) {
      if (ctx.signal.aborted) return
      authority.value = undefined
      if (explicit) accessError.value = formatDeletionFailure(error, explanations)
    }
  }
  watch(
    [() => session.value?.user.id, () => permissions.value.join(','), retry],
    ([userId, permKey, currentRetry], previousValues, cleanup) => {
      const controller = new AbortController()
      cleanup(() => {
        controller.abort()
        previewRequest?.abort()
      })
      const scopeKey = JSON.stringify([userId ?? '', permKey])
      const isRetryOnly =
        previousValues !== undefined &&
        activeScopeKey === scopeKey &&
        previousValues[2] !== currentRetry &&
        rows.value.length > 0
      const keepState = preserveOnReload
      preserveOnReload = false
      const explicitAuthorityCheck =
        previousValues !== undefined &&
        activeScopeKey === scopeKey &&
        previousValues[2] !== currentRetry &&
        !keepState
      activeScopeKey = scopeKey
      select()
      editor.value = undefined
      if (!usedInitialSearch) {
        search.value = initialSearch ? initialSearch() : ''
        usedInitialSearch = true
      } else if (!keepState && !isRetryOnly) {
        search.value = ''
      }
      if (!keepState) {
        success.value = operationError.value = ''
      }
      accessError.value = ''
      saving.value = false
      // Always clear in-flight load flags when replacing the AbortController so retry++ during page 2+ cannot deadlock.
      loading.value = refreshing.value = false
      if (!isRetryOnly) {
        more.value = false
        rows.value = []
        owners.value = new Map()
        pending.value = []
        uncertain.value = undefined
        authority.value = undefined
      }
      context = undefined
      if (!client || !session.value) {
        rows.value = []
        listFailure.value = 'denied'
        return
      }
      context = { client, session: session.value, signal: controller.signal }
      void load(true, isRetryOnly || keepState)
      void loadAuthority(context, explicitAuthorityCheck)
      if (!isRetryOnly || !owners.value.size) void loadOwners(context)
    },
    { immediate: true, flush: 'sync' },
  )
  watch(
    () => roles.value.join(','),
    () => {
      if (context && !mayPlan(permissions.value) && roles.value.includes('client') && !owners.value.size) {
        void loadOwners(context)
      }
    },
  )
  function removable(row: CourseTemplate) {
    return (
      mayReview(authority.value, row, mayPlan(permissions.value)) &&
      !uncertain.value &&
      !pending.value.some((op) => op.id === row.id)
    )
  }
  async function preview(row: CourseTemplate) {
    if (!context || saving.value || !removable(row)) return
    select(row)
    success.value = ''
    reviewing.value = checking.value = true
    previewRequest = new AbortController()
    const { signal } = previewRequest
    try {
      const result = await reviewTemplate({ ...context, signal }, row, mayPlan(permissions.value))
      if (signal.aborted) return
      linked.value = result.linked
      plan.value = result.plan
    } catch (error) {
      if (!signal.aborted) reviewError.value = formatDeletionFailure(error, explanations)
    } finally {
      if (!signal.aborted) checking.value = false
    }
  }
  function confirm() {
    if (!plan.value || !selected.value || saving.value || !removable(selected.value)) return
    try {
      uncertain.value = templateAttempt(plan.value, selected.value.id, acknowledged.value, confirmation.value)
    } catch {
      reviewError.value = explanations.changed
      return
    }
    select()
    void execute()
  }
  async function execute(operation?: TemplateReceipt) {
    const ctx = context
    const attempt = uncertain.value
    if (!ctx || saving.value || (!operation && !attempt)) return
    saving.value = true
    success.value = operationError.value = ''
    try {
      const result = operation ? await resumeTemplate(ctx, operation) : await confirmTemplate(ctx, attempt!)
      if (ctx.signal.aborted) return
      if (!operation) uncertain.value = undefined
      pending.value = pending.value.filter((existing) => existing.operation_id !== result.operation_id)
      if (result.status !== 'completed') {
        pending.value = [...pending.value, result]
        return
      }
      if (selected.value?.id === result.id) select()
      rows.value = rows.value.filter((row) => row.id !== result.id)
      invalidateDomainQueries('course-', 'templates:', 'dashboard')
      success.value = 'Die Kursvorlage wurde endgültig gelöscht.'
    } catch (error) {
      if (ctx.signal.aborted) return
      const reason = templateFailure(error)
      if (!operation && reason === 'changed') uncertain.value = undefined
      operationError.value = formatDeletionFailure(error, explanations)
    } finally {
      if (!ctx.signal.aborted) saving.value = false
    }
  }

  async function duplicateTemplate(row: CourseTemplate, title: string): Promise<boolean> {
    const ctx = context
    const trimmed = title.trim()
    if (!ctx || saving.value || duplicating.value || !trimmed || trimmed.length > 200) return false
    duplicateRequest?.abort()
    const controller = new AbortController()
    duplicateRequest = controller
    duplicating.value = true
    success.value = operationError.value = ''
    try {
      const raw = await sessionRequest(
        ctx.client,
        ctx.session,
        'duplicate_course_template',
        { p_id: row.id, p_title: trimmed },
        abortSignalAny([ctx.signal, controller.signal]),
      )
      if (ctx.signal.aborted || controller.signal.aborted) return false
      z.uuid().parse(raw)
      invalidateDomainQueries('course-', 'templates:', 'dashboard')
      select()
      preserveOnReload = true
      success.value = 'Kursvorlage dupliziert.'
      retry.value++
      return true
    } catch (error) {
      if (!ctx.signal.aborted && !controller.signal.aborted) {
        operationError.value =
          templateFailure(error) === 'denied'
            ? 'Keine Berechtigung zum Duplizieren dieser Vorlage.'
            : 'Kursvorlage konnte nicht dupliziert werden.'
      }
      return false
    } finally {
      if (duplicateRequest === controller) {
        duplicateRequest = undefined
        duplicating.value = false
      }
    }
  }

  async function duplicateTemplates(
    targets: readonly CourseTemplate[],
  ): Promise<{ created: number; failed: number }> {
    const ctx = context
    if (!ctx || !canBulkManage.value || saving.value || duplicating.value || !targets.length) {
      return { created: 0, failed: 0 }
    }
    duplicateRequest?.abort()
    const controller = new AbortController()
    duplicateRequest = controller
    duplicating.value = true
    success.value = operationError.value = ''
    let created = 0
    let failed = 0
    try {
      for (const row of targets) {
        if (ctx.signal.aborted || controller.signal.aborted) break
        const title = `${templateName(row)} (Kopie)`.slice(0, 200)
        try {
          const raw = await sessionRequest(
            ctx.client,
            ctx.session,
            'duplicate_course_template',
            { p_id: row.id, p_title: title },
            abortSignalAny([ctx.signal, controller.signal]),
          )
          z.uuid().parse(raw)
          created++
        } catch {
          failed++
        }
      }
      if (!ctx.signal.aborted && !controller.signal.aborted) {
        if (created > 0) {
          invalidateDomainQueries('course-', 'templates:', 'dashboard')
          preserveOnReload = true
          success.value = created === 1 ? 'Kursvorlage dupliziert.' : `${created} Kursvorlagen dupliziert.`
          if (failed > 0) {
            operationError.value = `${created} dupliziert, ${failed} fehlgeschlagen.`
          }
          retry.value++
        } else if (failed > 0) {
          operationError.value = `${failed} ${failed === 1 ? 'Vorlage konnte' : 'Vorlagen konnten'} nicht dupliziert werden.`
        }
      }
      return { created, failed }
    } finally {
      if (duplicateRequest === controller) {
        duplicateRequest = undefined
        duplicating.value = false
      }
    }
  }

  async function exportTemplatesJson(targets: readonly CourseTemplate[]): Promise<void> {
    const ctx = context
    if (!ctx || exporting.value || !targets.length) return
    exporting.value = true
    success.value = operationError.value = ''
    const exchangeCtx = {
      client: ctx.client,
      session: ctx.session,
      permissions: permissions.value,
      signal: ctx.signal,
      config,
    }
    try {
      if (targets.length === 1 && targets[0]) {
        const result = await portableExport(exchangeCtx, {
          kind: 'template',
          id: targets[0].id,
          materials: false,
          budget: false,
          assignee: false,
        })
        if (ctx.signal.aborted) return
        saveJson(result.output, result.filename)
        success.value = 'Vorlage als JSON exportiert.'
        return
      }
      const outputs: unknown[] = []
      let failed = 0
      for (const row of targets) {
        if (ctx.signal.aborted) return
        try {
          const result = await portableExport(exchangeCtx, {
            kind: 'template',
            id: row.id,
            materials: false,
            budget: false,
            assignee: false,
          })
          outputs.push(result.output)
        } catch {
          failed++
        }
      }
      if (ctx.signal.aborted) return
      if (!outputs.length) {
        operationError.value = 'JSON-Export fehlgeschlagen.'
        return
      }
      saveJson(
        {
          format: 'luminovia-course-templates-bundle-v1',
          exported_at: new Date().toISOString(),
          items: outputs,
        },
        'luminovia-kursvorlagen-auswahl.json',
      )
      success.value = `${outputs.length} Vorlagen als JSON exportiert.`
      if (failed > 0) {
        operationError.value = `${outputs.length} exportiert, ${failed} fehlgeschlagen.`
      }
    } catch {
      if (!ctx.signal.aborted) {
        operationError.value = 'JSON-Export fehlgeschlagen (ggf. Paketgröße überschritten).'
      }
    } finally {
      if (!ctx.signal.aborted) exporting.value = false
    }
  }

  async function reviewBulkTemplates(targets: readonly CourseTemplate[]): Promise<BulkTemplateDeleteItem[]> {
    const ctx = context
    if (!ctx || !canBulkManage.value || !targets.length) return []
    const uniqueTargets: CourseTemplate[] = []
    const seen = new Set<string>()
    for (const row of targets) {
      if (seen.has(row.id)) continue
      seen.add(row.id)
      uniqueTargets.push(row)
    }
    const results: BulkTemplateDeleteItem[] = new Array(uniqueTargets.length)
    const batchSize = 4
    for (let offset = 0; offset < uniqueTargets.length; offset += batchSize) {
      if (ctx.signal.aborted) break
      const slice = uniqueTargets.slice(offset, offset + batchSize)
      await Promise.all(
        slice.map(async (row, idx) => {
          const targetIndex = offset + idx
          if (!removable(row)) {
            results[targetIndex] = { row, linkedCount: 0, status: 'denied' }
            return
          }
          try {
            const result = await reviewTemplate(ctx, row, mayPlan(permissions.value))
            if (result.linked.length > 0) {
              results[targetIndex] = { row, linkedCount: result.linked.length, status: 'blocked' }
            } else if (!result.plan || !result.plan.can_confirm || result.plan.blockers.length > 0) {
              results[targetIndex] = { row, plan: result.plan, linkedCount: 0, status: 'blocked' }
            } else {
              results[targetIndex] = { row, plan: result.plan, linkedCount: 0, status: 'pending' }
            }
          } catch (error) {
            results[targetIndex] = {
              row,
              linkedCount: 0,
              status: templateFailure(error) === 'denied' ? 'denied' : 'failed',
            }
          }
        }),
      )
    }
    return results.filter((item): item is BulkTemplateDeleteItem => Boolean(item))
  }

  async function archiveTemplates(
    targets: readonly CourseTemplate[],
    archived: boolean,
  ): Promise<{ updated: number; failed: number }> {
    const ctx = context
    if (!ctx || !canBulkManage.value || saving.value || !targets.length) return { updated: 0, failed: 0 }
    saving.value = true
    success.value = operationError.value = ''
    let updated = 0
    let failed = 0
    const editorClient = new Proxy(ctx.client, {
      get(target, prop) {
        if (prop === 'rpc') {
          return (fn: string, args?: Record<string, unknown>) =>
            target.rpc(fn, args).setHeader('X-Luminovia-Editor', 'course-v1')
        }
        return Reflect.get(target, prop, target)
      },
    }) as SupabaseClient
    try {
      for (const row of targets) {
        if (ctx.signal.aborted) break
        const payload: Record<string, JsonValue> = {
          title: templateName(row),
          description: row.description ?? '',
          syllabus: row.syllabus ?? '',
          prerequisites: row.prerequisites ?? '',
          exam_required: row.exam_required,
          topic_ids: row.course_template_topics.map((t) => t.topic_id),
          archived,
        }
        if (row.owner_organisation_id) payload.owner_organisation_id = row.owner_organisation_id
        if (isAdmin.value) payload.p_admin_override = true
        try {
          await scopedRpc(
            {
              client: editorClient,
              session: ctx.session,
              signal: ctx.signal,
              permissions: permissions.value,
            },
            'save_course_template',
            { p_id: row.id, p_payload: payload },
          )
          updated++
        } catch {
          failed++
        }
      }
      if (!ctx.signal.aborted) {
        if (updated > 0) {
          invalidateDomainQueries('course-', 'templates:', 'dashboard')
          preserveOnReload = true
          success.value = archived
            ? `${updated} ${updated === 1 ? 'Vorlage' : 'Vorlagen'} archiviert.`
            : `${updated} ${updated === 1 ? 'Vorlage' : 'Vorlagen'} wiederhergestellt.`
          if (failed > 0) {
            operationError.value = `${updated} aktualisiert, ${failed} fehlgeschlagen.`
          }
          retry.value++
        } else if (failed > 0) {
          operationError.value = `${failed} ${failed === 1 ? 'Vorlage konnte' : 'Vorlagen konnten'} nicht aktualisiert werden.`
        }
      }
      return { updated, failed }
    } finally {
      if (!ctx.signal.aborted) saving.value = false
    }
  }

  async function confirmBulkTemplates(
    items: readonly BulkTemplateDeleteItem[],
    acknowledgedFlag: boolean,
    confirmText: string,
  ): Promise<{ deleted: number; failed: number; items: BulkTemplateDeleteItem[] }> {
    const ctx = context
    if (!ctx || saving.value) return { deleted: 0, failed: 0, items: [...items] }
    saving.value = true
    success.value = operationError.value = ''
    const next = items.map((item) => ({ ...item }))
    const deletedIds = new Set<string>()
    let deleted = 0
    let failed = 0
    try {
      for (const item of next) {
        if (ctx.signal.aborted) break
        if (item.status !== 'pending' || !item.plan) continue
        try {
          const attempt = templateAttempt(item.plan, item.row.id, acknowledgedFlag, confirmText.trim())
          const receipt = await confirmTemplate(ctx, attempt)
          if (receipt.status === 'completed') {
            item.status = 'deleted'
            deletedIds.add(item.row.id)
            deleted++
          } else {
            item.status = 'failed'
            failed++
          }
        } catch {
          item.status = 'failed'
          failed++
        }
      }
      if (!ctx.signal.aborted && deletedIds.size > 0) {
        rows.value = rows.value.filter((row) => !deletedIds.has(row.id))
        if (selected.value && deletedIds.has(selected.value.id)) select()
        invalidateDomainQueries('course-', 'templates:', 'dashboard')
        success.value = `${deleted} ${deleted === 1 ? 'Kursvorlage' : 'Kursvorlagen'} endgültig gelöscht.`
      }
      return { deleted, failed, items: next }
    } finally {
      if (!ctx.signal.aborted) saving.value = false
    }
  }

  const actorId = computed(() => session.value?.user.id ?? '')

  // --- Filters, sort & saved presets ---
  const statusFilter = ref<TemplateStatusFilter>('all')
  const examFilter = ref<TemplateExamFilter>('all')
  const ownerFilter = ref('all')
  const sortBy = ref<TemplateSortBy>('title')

  const presetScope = 'template-directory'
  const filterPresets = shallowRef<FilterPreset<TemplateFilterPreset>[]>([])

  watch(
    actorId,
    (id) => {
      filterPresets.value = id ? loadFilterPresets<TemplateFilterPreset>(presetScope, id) : []
    },
    { immediate: true },
  )

  function saveCurrentPreset(name: string) {
    const trimmed = name.trim()
    if (!trimmed || !actorId.value) return
    filterPresets.value = saveFilterPreset<TemplateFilterPreset>(presetScope, actorId.value, trimmed, {
      search: search.value,
      status: statusFilter.value,
      exam: examFilter.value,
      owner: ownerFilter.value,
      sort: sortBy.value,
    })
  }

  function applyPreset(preset: FilterPreset<TemplateFilterPreset>) {
    search.value = preset.filters.search
    statusFilter.value = preset.filters.status
    examFilter.value = preset.filters.exam
    ownerFilter.value = preset.filters.owner
    sortBy.value = preset.filters.sort
  }

  function removePreset(id: string) {
    if (!actorId.value) return
    filterPresets.value = deleteFilterPreset<TemplateFilterPreset>(presetScope, actorId.value, id)
  }

  const ownerOptions = computed(() => {
    const seen = new Map<string, string>()
    for (const row of rows.value) {
      if (row.owner_organisation_id) {
        seen.set(row.owner_organisation_id, owners.value.get(row.owner_organisation_id) ?? 'Unternehmen')
      }
    }
    return [...seen.entries()]
      .map(([id, name]) => ({ id, name }))
      .sort((a, b) => a.name.localeCompare(b.name, 'de'))
  })

  const hasPlatformTemplates = computed(() => rows.value.some((row) => !row.owner_organisation_id))

  const filteredListItems = computed(() => {
    const matched = listItems.value.filter((item) => {
      const row = item.row
      if (statusFilter.value === 'active' && row.archived_at) return false
      if (statusFilter.value === 'archived' && !row.archived_at) return false
      if (examFilter.value === 'required' && !row.exam_required) return false
      if (examFilter.value === 'optional' && row.exam_required) return false
      if (ownerFilter.value === 'platform' && row.owner_organisation_id) return false
      if (
        ownerFilter.value !== 'all' &&
        ownerFilter.value !== 'platform' &&
        row.owner_organisation_id !== ownerFilter.value
      ) {
        return false
      }
      return true
    })
    return [...matched].sort((a, b) => {
      if (sortBy.value === 'status') {
        const aArch = a.row.archived_at ? 1 : 0
        const bArch = b.row.archived_at ? 1 : 0
        if (aArch !== bArch) return aArch - bArch
      } else if (sortBy.value === 'owner') {
        const aOwner = a.row.owner_organisation_id
          ? (owners.value.get(a.row.owner_organisation_id) ?? 'Unternehmen')
          : 'Plattform'
        const bOwner = b.row.owner_organisation_id
          ? (owners.value.get(b.row.owner_organisation_id) ?? 'Unternehmen')
          : 'Plattform'
        const cmp = aOwner.localeCompare(bOwner, 'de')
        if (cmp !== 0) return cmp
      }
      return templateName(a.row).localeCompare(templateName(b.row), 'de')
    })
  })
  const filteredVisible = computed(() => filteredListItems.value.map((item) => item.row))

  const activeFilters = computed<TemplateFilterChip[]>(() => {
    const pills: TemplateFilterChip[] = []
    if (search.value.trim()) {
      pills.push({ key: 'search', label: `Suche: ${search.value.trim()}`, clear: () => (search.value = '') })
    }
    if (statusFilter.value !== 'all') {
      pills.push({
        key: 'status',
        label: `Status: ${statusFilter.value === 'active' ? 'Aktiv' : 'Archiviert'}`,
        clear: () => (statusFilter.value = 'all'),
      })
    }
    if (examFilter.value !== 'all') {
      pills.push({
        key: 'exam',
        label: `Prüfung: ${examFilter.value === 'required' ? 'Mit Prüfung' : 'Ohne Prüfung'}`,
        clear: () => (examFilter.value = 'all'),
      })
    }
    if (ownerFilter.value !== 'all') {
      const label =
        ownerFilter.value === 'platform'
          ? 'Plattform'
          : (owners.value.get(ownerFilter.value) ?? 'Unternehmen')
      pills.push({
        key: 'owner',
        label: `Eigentümer: ${label}`,
        clear: () => (ownerFilter.value = 'all'),
      })
    }
    if (sortBy.value !== 'title') {
      pills.push({
        key: 'sort',
        label: `Sortierung: ${sortBy.value === 'status' ? 'Status' : 'Eigentümer'}`,
        clear: () => (sortBy.value = 'title'),
      })
    }
    return pills
  })

  function clearFilter(key: string) {
    activeFilters.value.find((pill) => pill.key === key)?.clear()
  }

  function resetAllFilters() {
    search.value = ''
    statusFilter.value = 'all'
    examFilter.value = 'all'
    ownerFilter.value = 'all'
    sortBy.value = 'title'
  }

  // --- Duplicate template prompt ---
  const duplicateTarget = shallowRef<CourseTemplate>()

  function openDuplicate(row: CourseTemplate) {
    duplicateTarget.value = row
  }

  function closeDuplicate() {
    if (!duplicating.value) duplicateTarget.value = undefined
  }

  async function submitDuplicate(title: string) {
    const target = duplicateTarget.value
    if (!target || duplicating.value) return
    const ok = await duplicateTemplate(target, title)
    if (ok) duplicateTarget.value = undefined
  }

  // --- Archive confirmation dialog ---
  const archiveConfirm = shallowRef<TemplateArchiveConfirm>()

  function openArchiveConfirm(targets: CourseTemplate[], archived: boolean) {
    if (!targets.length || saving.value) return
    archiveConfirm.value = { targets, archived }
  }

  function closeArchiveConfirm() {
    if (!saving.value) archiveConfirm.value = undefined
  }

  async function confirmArchiveAction() {
    const pendingArchive = archiveConfirm.value
    if (!pendingArchive || saving.value) return
    archiveConfirm.value = undefined
    const result = await archiveTemplates(pendingArchive.targets, pendingArchive.archived)
    if (result.updated > 0) {
      clearSelection()
      bulkMode.value = false
    }
  }

  // --- CSV export ---
  function exportTemplatesCsv(selectedOnly = false) {
    const source = selectedOnly
      ? filteredVisible.value.filter((row) => selectedIds.value.has(row.id))
      : filteredVisible.value
    if (!source.length) return
    const data = source.map((row) => [
      templateName(row),
      row.owner_organisation_id
        ? (owners.value.get(row.owner_organisation_id) ?? 'Unternehmen')
        : 'Plattform',
      row.archived_at ? 'Archiviert' : 'Aktiv',
      row.exam_required ? 'Mit Prüfung' : 'Ohne Prüfung',
      row.id,
    ])
    downloadCsv(
      selectedOnly ? 'luminovia-kursvorlagen-auswahl.csv' : 'luminovia-kursvorlagen.csv',
      ['Titel', 'Eigentümer', 'Status', 'Prüfung', 'Vorlagen-ID'],
      data,
    )
  }

  // --- Multi-select bulk actions (admin & management) ---
  const canBulkSelect = computed(() => canBulkManage.value && (bulkMode.value || rows.value.length > 0))
  const bulkMode = ref(false)
  const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
  const lastSelectedId = ref('')
  const bulkDialogOpen = ref(false)
  const bulkLoading = ref(false)
  const bulkItems = shallowRef<BulkTemplateDeleteItem[]>([])
  const bulkNotice = ref('')

  const selectedTemplates = computed(() =>
    filteredListItems.value.filter((item) => selectedIds.value.has(item.row.id)),
  )
  watch(filteredListItems, (visibleItems) => {
    if (!selectedIds.value.size) return
    const visibleIds = new Set(visibleItems.map((item) => item.row.id))
    let removed = false
    const next = new Set<string>()
    for (const id of selectedIds.value) {
      if (visibleIds.has(id)) next.add(id)
      else removed = true
    }
    if (removed) {
      selectedIds.value = next
      if (lastSelectedId.value && !visibleIds.has(lastSelectedId.value)) lastSelectedId.value = ''
    }
  })
  const selectedTemplateRows = computed(() => selectedTemplates.value.map((item) => item.row))
  const selectedActiveTemplates = computed(() =>
    selectedTemplates.value.filter((item) => !item.row.archived_at).map((item) => item.row),
  )
  const selectedArchivedTemplates = computed(() =>
    selectedTemplates.value.filter((item) => !!item.row.archived_at).map((item) => item.row),
  )
  const selectedRemovableTargets = computed(() =>
    selectedTemplates.value.filter((item) => item.removable).map((item) => item.row),
  )
  const showBulkBar = computed(() => canBulkManage.value && (bulkMode.value || selectedIds.value.size > 0))

  watch(bulkMode, (enabled) => {
    if (!enabled) clearSelection()
  })
  watch(retry, () => {
    clearSelection()
  })

  function openEdit(row: CourseTemplate) {
    select(row)
    editor.value = 'edit'
  }

  function toggleSelect(id: string, shiftKey = false) {
    const next = new Set(selectedIds.value)
    const shouldSelect = !next.has(id)
    if (shiftKey && lastSelectedId.value && lastSelectedId.value !== id) {
      const ordered = filteredListItems.value.map((item) => item.row.id)
      const startIdx = ordered.indexOf(lastSelectedId.value)
      const endIdx = ordered.indexOf(id)
      if (startIdx >= 0 && endIdx >= 0) {
        const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
        for (let i = from; i <= to; i++) {
          const rangeId = ordered[i]
          if (!rangeId) continue
          if (shouldSelect) next.add(rangeId)
          else next.delete(rangeId)
        }
        selectedIds.value = next
        lastSelectedId.value = id
        return
      }
    }
    if (shouldSelect) next.add(id)
    else next.delete(id)
    selectedIds.value = next
    lastSelectedId.value = id
  }

  function selectAllVisible() {
    selectedIds.value = new Set(filteredListItems.value.map((item) => item.row.id))
  }

  function clearSelection() {
    selectedIds.value = new Set()
    lastSelectedId.value = ''
  }

  function exitBulkMode() {
    bulkMode.value = false
    clearSelection()
  }

  async function runBulkDuplicate() {
    const targets = selectedTemplateRows.value
    if (!targets.length || saving.value || duplicating.value) return
    const result = await duplicateTemplates(targets)
    if (result.created > 0) {
      clearSelection()
      bulkMode.value = false
    }
  }

  async function runBulkJsonExport() {
    const targets = selectedTemplateRows.value
    if (!targets.length || exporting.value) return
    await exportTemplatesJson(targets)
  }

  function requestBulkArchive(archived: boolean) {
    const targets = archived ? selectedActiveTemplates.value : selectedArchivedTemplates.value
    if (!targets.length || saving.value) return
    openArchiveConfirm(targets, archived)
  }

  async function openBulkDelete() {
    const targets = selectedRemovableTargets.value
    if (!targets.length || saving.value) return
    bulkDialogOpen.value = true
    bulkLoading.value = true
    bulkNotice.value = ''
    bulkItems.value = []
    try {
      bulkItems.value = await reviewBulkTemplates(targets)
    } finally {
      bulkLoading.value = false
    }
  }

  function closeBulkDelete() {
    if (!saving.value) bulkDialogOpen.value = false
  }

  async function executeBulkDelete(acknowledgedFlag: boolean, confirmText: string) {
    const hasConfirmable = bulkItems.value.some((item) => item.status === 'pending' && item.plan)
    if (
      bulkLoading.value ||
      saving.value ||
      !hasConfirmable ||
      !acknowledgedFlag ||
      confirmText.trim() !== 'DELETE'
    ) {
      return
    }
    const result = await confirmBulkTemplates(bulkItems.value, acknowledgedFlag, confirmText)
    bulkItems.value = result.items
    if (result.failed === 0) {
      bulkDialogOpen.value = false
      clearSelection()
      bulkMode.value = false
    } else {
      bulkNotice.value = `${result.deleted} gelöscht, ${result.failed} fehlgeschlagen.`
    }
  }

  function handleBulkMenu(key: string) {
    if (key === 'duplicate') void runBulkDuplicate()
    else if (key === 'json') void runBulkJsonExport()
    else if (key === 'csv') exportTemplatesCsv(true)
    else if (key === 'archive') requestBulkArchive(true)
    else if (key === 'restore') requestBulkArchive(false)
    else if (key === 'delete') void openBulkDelete()
  }

  return {
    actorId,
    permissions,
    roles,
    canPlan,
    canManage,
    isAdmin,
    canBulkManage,
    editor,
    search,
    rows,
    more,
    loading,
    refreshing,
    exporting,
    listFailure,
    selected,
    pending,
    uncertain,
    reviewing,
    checking,
    saving,
    duplicating,
    acknowledged,
    confirmation,
    plan,
    linked,
    reviewError,
    operationError,
    success,
    accessError,
    retry,
    owners,
    visible,
    listItems,
    canShowActions,
    saved,
    cancelReview,
    select,
    load,
    removable,
    preview,
    confirm,
    execute,
    duplicateTemplate,
    duplicateTemplates,
    exportTemplatesJson,
    archiveTemplates,
    reviewBulkTemplates,
    confirmBulkTemplates,
    statusFilter,
    examFilter,
    ownerFilter,
    sortBy,
    filterPresets,
    saveCurrentPreset,
    applyPreset,
    removePreset,
    ownerOptions,
    hasPlatformTemplates,
    filteredListItems,
    filteredVisible,
    activeFilters,
    clearFilter,
    resetAllFilters,
    duplicateTarget,
    openDuplicate,
    closeDuplicate,
    submitDuplicate,
    archiveConfirm,
    openArchiveConfirm,
    closeArchiveConfirm,
    confirmArchiveAction,
    exportTemplatesCsv,
    canBulkSelect,
    bulkMode,
    selectedIds,
    bulkDialogOpen,
    bulkLoading,
    bulkItems,
    bulkNotice,
    selectedActiveTemplates,
    selectedArchivedTemplates,
    selectedRemovableTargets,
    showBulkBar,
    openEdit,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    exitBulkMode,
    closeBulkDelete,
    executeBulkDelete,
    handleBulkMenu,
  }
}
