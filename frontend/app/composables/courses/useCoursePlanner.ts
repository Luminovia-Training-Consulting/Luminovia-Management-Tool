import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { companyLimit, type ActiveCompany } from '~/lib/company-directory'
import type { CourseDetail } from '~/lib/course-library'
import {
  mayPlan,
  planCompanies,
  planSeries,
  planningFailure,
  runDraft,
  saveRun,
  seriesPayload,
  unconfirmed,
  type SeriesDraft,
  type SeriesResult,
} from '~/lib/course-planning'
import { adoptTime, readClasses, type Adoption, type Selection } from '~/lib/course-presets'
import { readTemplates, templateLimit, type CourseTemplate } from '~/lib/template-library'
import { safeRandomUuid } from '~/lib/random-uuid'

export interface CoursePlannerOptions {
  mode: 'single' | 'series'
  run?: CourseDetail
  template?: CourseTemplate
  onClose: () => void
  onSaved: (ids: string[]) => void
}

/** Manages single-run and course-series planning drafts, presets, lookups, conflict review, and saving. */
export function useCoursePlanner(opts: CoursePlannerOptions) {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()
  const initial = session.value
  const controller = new AbortController()
  const { signal } = controller
  const ctx =
    client && initial && mayPlan(permissions.value)
      ? { client, session: initial, permissions: permissions.value, signal }
      : undefined
  onScopeDispose(() => controller.abort())
  watch([() => session.value?.user.id, () => permissions.value.join(',')], () => {
    controller.abort()
    opts.onClose()
  })

  const draft = ref(runDraft(opts.run, opts.template))
  const count = ref('2')
  const weeks = ref('1')
  const preset = ref<Selection>()
  const classes = shallowRef<string[]>([])
  const pickClasses = ref(false)
  const { capabilities } = useInstallation()
  const {
    value: options,
    status,
    reload,
  } = useCourseQuery(
    () => (pickClasses.value && capabilities.value?.lms ? draft.value.company : ''),
    (context) => readClasses(context, draft.value.company),
    { cacheKey: 'course-planner:classes' },
  )
  watch(
    () => draft.value.company,
    () => {
      preset.value = undefined
      classes.value = []
      pickClasses.value = false
    },
  )
  watch(count, (value) => (classes.value = classes.value.slice(0, Number(value))))
  watch(
    [() => draft.value.delivery, () => draft.value.venue],
    () => {
      if (preset.value) preset.value.apply_delivery = false
    },
    { flush: 'sync' },
  )

  function adopt(value: Adoption) {
    const current = draft.value
    if (current.company !== value.selection.organisation_id || busy.value) return
    if (value.delivery) current.delivery = value.delivery
    if (value.times)
      for (const slot of current.slots) {
        slot.start = adoptTime(slot.start, value.selection.starts_at)
        slot.end = adoptTime(slot.end, value.selection.ends_at)
      }
    preset.value = value.selection
  }

  const templates = shallowRef<CourseTemplate[]>(opts.template ? [opts.template] : [])
  const companies = shallowRef<ActiveCompany[]>([])
  const moreTemplates = ref(false)
  const moreCompanies = ref(false)
  const loading = ref(0)
  const busy = ref(false)
  const uncertain = ref(false)
  const failure = ref('')
  type Source = 'companies' | 'templates'
  const loadErrors = shallowRef<Source[]>([])
  const review = shallowRef<{ body: SeriesDraft; request: string; result: SeriesResult }>()
  let templateCursor: string | undefined
  let companyCursor: string | undefined

  async function load(kind: Source) {
    if (!ctx) return
    loadErrors.value = loadErrors.value.filter((source) => source !== kind)
    loading.value++
    try {
      if (kind === 'templates') {
        const rows = await readTemplates(ctx, templateCursor)
        templateCursor = rows.at(-1)?.id
        templates.value = templates.value.concat(rows.filter((t) => t.id !== opts.template?.id))
        moreTemplates.value = rows.length === templateLimit
      } else {
        const rows = await planCompanies(ctx, companyCursor)
        companyCursor = rows.at(-1)?.id
        companies.value = companies.value.concat(rows.filter((c) => !c.archived_at))
        moreCompanies.value = rows.length === companyLimit
      }
    } catch {
      if (!signal.aborted) loadErrors.value = [...loadErrors.value, kind]
    } finally {
      loading.value--
    }
  }
  if (!opts.run && ctx) {
    void load('companies')
    void load('templates')
  }

  async function submit() {
    if (!ctx || busy.value || loading.value || uncertain.value || review.value?.result.conflicts.length)
      return
    if (
      !opts.run &&
      (!templates.value.some(
        (t) =>
          t.id === draft.value.template &&
          !t.archived_at &&
          (!t.owner_organisation_id || t.owner_organisation_id === draft.value.company),
      ) ||
        (draft.value.company && !companies.value.some((c) => c.id === draft.value.company)))
    ) {
      failure.value = 'Bitte eine gültige Vorlage und bei Bedarf eine Firma auswählen.'
      return
    }
    busy.value = true
    failure.value = ''
    try {
      if (opts.mode === 'single') {
        const id = await saveRun(ctx, draft.value, opts.run)
        if (!signal.aborted) opts.onSaved([id])
        return
      }
      const reviewed = review.value
      if (
        !reviewed &&
        classes.value.some(
          (id) => id && (!capabilities.value?.lms || !options.value?.some((row) => row.id === id)),
        )
      )
        throw new Error('class')
      const body =
        reviewed?.body ??
        seriesPayload(draft.value, Number(count.value), Number(weeks.value), classes.value, preset.value)
      const result = await planSeries(ctx, body, reviewed?.request ?? null)
      if (signal.aborted) return
      if (result.run_ids.length) opts.onSaved(result.run_ids)
      else review.value = { body, result, request: reviewed?.request ?? safeRandomUuid() }
    } catch (error) {
      if (signal.aborted) return
      failure.value = planningFailure(error)
      if (opts.mode === 'single' && failure.value === unconfirmed) uncertain.value = true
    } finally {
      busy.value = false
    }
  }
  function close() {
    if (!busy.value) opts.onClose()
  }
  function adjust() {
    review.value = undefined
    failure.value = ''
  }

  return {
    ctx,
    capabilities,
    draft,
    count,
    weeks,
    preset,
    classes,
    pickClasses,
    options,
    status,
    reload,
    adopt,
    templates,
    companies,
    moreTemplates,
    moreCompanies,
    loading,
    busy,
    uncertain,
    failure,
    loadErrors,
    review,
    load,
    submit,
    close,
    adjust,
  }
}
