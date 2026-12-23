import { computed, ref, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { membershipCompanies } from '~/lib/company-contracts'
import { companyLimit } from '~/lib/company-directory'
import { canManageTemplates, mayPlan, planCompanies } from '~/lib/course-planning'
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
  templateAccess,
  templateAttempt,
  templateFailure,
  templateOperations,
  type TemplateAccess,
  type TemplateAttempt,
  type TemplatePlan,
  type TemplateReceipt,
} from '~/lib/template-removal'

const explanations = {
  denied: 'Für diese Vorlage fehlt die Löschberechtigung oder die Vorlage ist noch in Verwendung.',
  session: 'Die Anmeldung hat sich geändert. Bitte melde dich erneut an.',
  changed: 'Die Vorschau ist abgelaufen oder der Löschumfang hat sich geändert. Prüfe die Vorlage erneut.',
  unavailable: 'Der Löschdienst ist momentan nicht verfügbar.',
}

/** Manages course template listing, filtering, selection, and guarded deletion workflows. */
export function useTemplateDirectory(initialSearch?: () => string) {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()
  const { roles } = useSessionRoles(() => !mayPlan(permissions.value))
  const editor = ref<'new' | 'edit' | 'single' | 'series'>()
  const search = ref('')
  const rows = shallowRef<CourseTemplate[]>([])
  const more = ref(false)
  const loading = ref(false)
  const listFailure = ref<'denied' | 'unavailable'>()
  const selected = shallowRef<CourseTemplate>()
  const authority = shallowRef<TemplateAccess>()
  const pending = shallowRef<TemplateReceipt[]>([])
  const uncertain = shallowRef<TemplateAttempt>()
  const reviewing = ref(false)
  const checking = ref(false)
  const saving = ref(false)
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
  let context: TemplateContext | undefined
  let previewRequest: AbortController | undefined

  const canPlan = computed(() => mayPlan(permissions.value))
  const canManage = computed(() => canManageTemplates(permissions.value, roles.value))

  const visible = computed(() => {
    const term = search.value.trim().toLocaleLowerCase('de')
    return rows.value
      .filter((row) => templateName(row).toLocaleLowerCase('de').includes(term))
      .sort((a, b) => templateName(a).localeCompare(templateName(b), 'de'))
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
    retry.value++
    success.value = 'Vorlage gespeichert.'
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
  async function load() {
    const ctx = context
    if (!ctx || loading.value) return
    loading.value = true
    listFailure.value = undefined
    try {
      const batch = await readTemplates(ctx, rows.value.at(-1)?.id)
      if (ctx.signal.aborted) return
      rows.value = [...rows.value, ...batch]
      more.value = batch.length === templateLimit
    } catch (error) {
      if (ctx.signal.aborted) return
      listFailure.value = templateFailure(error) === 'unavailable' ? 'unavailable' : 'denied'
      if (listFailure.value === 'denied') {
        select()
        rows.value = []
        more.value = false
      }
    } finally {
      if (!ctx.signal.aborted) loading.value = false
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
  async function loadAuthority(ctx: TemplateContext) {
    try {
      const access = await templateAccess(ctx)
      if (!access.kinds.includes('course_template')) return
      const operations = await templateOperations(ctx)
      if (!ctx.signal.aborted) {
        authority.value = access
        pending.value = operations
      }
    } catch (error) {
      if (!ctx.signal.aborted) accessError.value = explanations[templateFailure(error)]
    }
  }
  watch(
    [() => session.value?.access_token, () => permissions.value.join(','), retry],
    (_, __, cleanup) => {
      const controller = new AbortController()
      cleanup(() => {
        controller.abort()
        previewRequest?.abort()
      })
      select()
      editor.value = undefined
      search.value = !usedInitialSearch && initialSearch ? initialSearch() : ''
      usedInitialSearch = true
      success.value = accessError.value = operationError.value = ''
      saving.value = loading.value = more.value = false
      rows.value = []
      owners.value = new Map()
      pending.value = []
      uncertain.value = undefined
      authority.value = undefined
      context = undefined
      if (!client || !session.value) {
        listFailure.value = 'denied'
        return
      }
      context = { client, session: session.value, signal: controller.signal }
      void load()
      void loadAuthority(context)
      void loadOwners(context)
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
      if (!signal.aborted) reviewError.value = explanations[templateFailure(error)]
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
      success.value = 'Die Kursvorlage wurde endgültig gelöscht.'
    } catch (error) {
      if (ctx.signal.aborted) return
      const reason = templateFailure(error)
      if (!operation && reason === 'changed') uncertain.value = undefined
      operationError.value = explanations[reason]
    } finally {
      if (!ctx.signal.aborted) saving.value = false
    }
  }

  return {
    permissions,
    roles,
    canPlan,
    canManage,
    editor,
    search,
    rows,
    more,
    loading,
    listFailure,
    selected,
    pending,
    uncertain,
    reviewing,
    checking,
    saving,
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
  }
}
