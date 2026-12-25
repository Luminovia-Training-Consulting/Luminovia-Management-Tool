import { computed, ref, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  applyOfferCreatorDraftPayload,
  buildCourseRunJobRequest,
  buildJobQuotePreview,
  buildStandaloneJobRequest,
  createEmptyJobDraft,
  discardOfferCreatorDraft,
  draftFromCourseRunDefaults,
  duplicateOfferCreatorDraft,
  jobCreateErrorMessage,
  listOfferCreatorDrafts,
  loadCourseRunJobDefaults,
  loadJobCreateAccess,
  loadOfferCreatorDraft,
  saveOfferCreatorDraft,
  serializeOfferCreatorDraft,
  submitJobCreateRequest,
  suggestedTotal,
  type CourseRunDefaults,
  type JobCreateAccess,
  type JobCreateCurrency,
  type JobCreateDelivery,
  type JobCreateDraft,
  type JobCreateMode,
  type JobCreateRateUnit,
  type JobCreateShareMode,
  type JobCreateStatus,
  type OfferCreatorDraft,
} from '~/lib/job-create'
import { createScopedSessionRpc } from '~/lib/order-request'
import { activeCompanies, type AccountCompany } from '~/lib/people-management'
import { readTopics, type ProfileTopic } from '~/lib/profile'
import { invalidateDomainQueries } from '~/lib/query-client'
import { retries } from '~/lib/request-key'
import { accessDenied } from '~/lib/scoped-rpc'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { listPresets, type CommercialPreset } from '~/lib/training-price'
import { safeRandomUuid } from '~/lib/random-uuid'

export const deliveryItems: PortalSelectItem[] = [
  selectItem('Online', 'online'),
  selectItem('Vor Ort', 'onsite'),
]
export const currencyItems: PortalSelectItem[] = [
  selectItem('EUR', 'EUR'),
  selectItem('AUD', 'AUD'),
  selectItem('USD', 'USD'),
  selectItem('CHF', 'CHF'),
]
export const rateUnitItems: PortalSelectItem[] = [
  selectItem('Pauschal', 'fixed_total'),
  selectItem('Pro Tag', 'per_day'),
  selectItem('Pro Stunde', 'per_hour'),
  selectItem('Pro Unterrichtseinheit', 'per_teaching_unit'),
]
export const statusItems: PortalSelectItem[] = [
  selectItem('Entwurf', 'draft'),
  selectItem('Veröffentlicht', 'published'),
]

export function useJobCreateForm(options: {
  open: () => boolean
  courseRunId: () => string | null | undefined
  initialOrganisationId: () => string | null | undefined
  onCreated: (jobId: string) => void
  onClose: () => void
}) {
  const client = usePortal()
  const { session, authenticated, permissions } = usePortalAuth()

  const loadState = ref<'loading' | 'denied' | 'unavailable'>('loading')
  const ready = ref(false)
  const saving = ref(false)
  const formError = ref('')
  const reloadTick = ref(0)

  const access = shallowRef<JobCreateAccess>({ can_manage_gross: false })
  const runDefaults = shallowRef<CourseRunDefaults | null>(null)
  const companies = shallowRef<AccountCompany[]>([])
  const topics = shallowRef<ProfileTopic[]>([])
  const draft = ref<JobCreateDraft>(createEmptyJobDraft(options.initialOrganisationId()))

  const presets = shallowRef<CommercialPreset[]>([])
  const presetsLoading = ref(false)
  const presetsError = ref('')
  const presetsLoadedFor = ref('')
  const selectedPresetId = ref('')
  const appliedPreset = shallowRef<CommercialPreset | null>(null)

  const creatorDrafts = shallowRef<OfferCreatorDraft[]>([])
  const selectedDraftId = ref('')
  const activeDraftId = ref('')
  const activeDraftRevision = ref(0)
  const draftsLoading = ref(false)
  const draftsBusy = ref(false)
  const draftsError = ref('')
  const draftsNotice = ref('')

  let loadAbort: AbortController | undefined
  let presetAbort: AbortController | undefined
  let draftAbort: AbortController | undefined
  let submitAbort: AbortController | undefined
  let attemptKey = retries()

  const isCourseRun = computed(() => Boolean(options.courseRunId()))
  const activeOrgId = computed(() => runDefaults.value?.organisation_id || draft.value.organisationId || '')
  const canUseGross = computed(() => access.value.can_manage_gross)
  const canUseOwnPricing = computed(() => Boolean(access.value.can_manage_own_course_pricing))
  const creationMode = computed<JobCreateMode>(() => draft.value.creationMode ?? 'capacity')
  const creationModeItems = computed<PortalSelectItem[]>(() => [
    selectItem('Kapazitätsauftrag (Kapazität 1)', 'capacity'),
    ...(!draft.value.ownLecturersOnly ? [selectItem('Standardauftrag (Netto)', 'standard')] : []),
    ...(draft.value.ownLecturersOnly || canUseGross.value || canUseOwnPricing.value
      ? [selectItem('Provisionsauftrag (Brutto / Intern)', 'commission')]
      : []),
  ])
  const showGrossMode = computed(
    () =>
      !draft.value.ownLecturersOnly &&
      (isCourseRun.value || creationMode.value !== 'standard') &&
      (canUseGross.value || canUseOwnPricing.value),
  )
  const showPresets = computed(() => showGrossMode.value && canUseGross.value && Boolean(activeOrgId.value))
  const shareModeItems = computed<PortalSelectItem[]>(() => [
    ...(canUseGross.value ? [selectItem('Standardregel', 'default')] : []),
    selectItem('Prozentanteil', 'percent'),
    selectItem('Fest je Unterrichtstag', 'daily'),
    selectItem('Fester Gesamtanteil', 'fixed'),
  ])
  const companyItems = computed<PortalSelectItem[]>(() => [
    selectItem('Neue Organisation anlegen', ''),
    ...companies.value.map((company) => selectItem(company.name, company.id)),
  ])
  const estimatedTotal = computed(() => suggestedTotal(draft.value, runDefaults.value?.sessions ?? []))
  const quotePreview = computed(() =>
    buildJobQuotePreview(draft.value, access.value, appliedPreset.value, runDefaults.value?.sessions ?? []),
  )

  function resetDraftState() {
    creatorDrafts.value = []
    selectedDraftId.value = ''
    activeDraftId.value = ''
    activeDraftRevision.value = 0
    draftsError.value = ''
    draftsNotice.value = ''
  }

  async function initialize() {
    loadAbort?.abort()
    presetAbort?.abort()
    draftAbort?.abort()
    if (!options.open()) return
    const actor = session.value
    if (!client || !authenticated.value || !actor || !permissions.value.includes('jobs.manage')) {
      ready.value = false
      loadState.value = 'denied'
      return
    }
    const controller = new AbortController()
    loadAbort = controller
    loadState.value = 'loading'
    ready.value = false
    formError.value = ''
    attemptKey = retries()
    presets.value = []
    presetsLoadedFor.value = ''
    presetsError.value = ''
    selectedPresetId.value = ''
    appliedPreset.value = null
    resetDraftState()
    const rpc = createScopedSessionRpc(client, actor, controller.signal)
    const runId = options.courseRunId()
    try {
      const [loadedAccess, loadedRun, loadedCompanies, loadedTopics, loadedDrafts] = await Promise.all([
        loadJobCreateAccess(rpc),
        runId ? loadCourseRunJobDefaults(rpc, runId) : Promise.resolve(null),
        runId
          ? Promise.resolve<AccountCompany[]>([])
          : activeCompanies({
              client,
              session: actor,
              signal: controller.signal,
              permissions: permissions.value,
            }).catch(() => []),
        runId
          ? Promise.resolve<ProfileTopic[]>([])
          : readTopics(client, actor, controller.signal).catch(() => []),
        listOfferCreatorDrafts(rpc, runId || null).catch(() => null),
      ])
      if (controller.signal.aborted) return
      access.value = loadedAccess
      runDefaults.value = loadedRun
      companies.value = loadedCompanies
      topics.value = loadedTopics.filter((topic) => !topic.archived_at)
      creatorDrafts.value = loadedDrafts ?? []
      draft.value = loadedRun
        ? draftFromCourseRunDefaults(loadedRun)
        : createEmptyJobDraft(options.initialOrganisationId())
      if (!loadedAccess.can_manage_gross && loadedAccess.can_manage_own_course_pricing) {
        draft.value.shareMode = 'percent'
      }
      ready.value = true
    } catch (reason) {
      if (!controller.signal.aborted) {
        loadState.value = accessDenied(reason) ? 'denied' : 'unavailable'
      }
    }
  }

  watch(
    [options.open, options.courseRunId, () => session.value?.user.id, reloadTick],
    () => void initialize(),
    { immediate: true, flush: 'sync' },
  )

  watch(activeOrgId, () => {
    presets.value = []
    presetsLoadedFor.value = ''
    presetsError.value = ''
    selectedPresetId.value = ''
    appliedPreset.value = null
  })

  watch(
    () => draft.value.ownLecturersOnly,
    (internal) => {
      if (internal) {
        appliedPreset.value = null
        selectedPresetId.value = ''
        if (draft.value.creationMode === 'standard') {
          draft.value.creationMode = 'capacity'
        }
      }
    },
  )

  async function ensurePresets(force = false) {
    const orgId = activeOrgId.value
    const actor = session.value
    if (!orgId || !client || !actor || !canUseGross.value) return
    if ((!force && presetsLoadedFor.value === orgId) || presetsLoading.value) return
    presetAbort?.abort()
    const controller = new AbortController()
    presetAbort = controller
    presetsLoading.value = true
    presetsError.value = ''
    const rpc = createScopedSessionRpc(client, actor, controller.signal)
    try {
      const list = await listPresets(rpc, orgId)
      if (!controller.signal.aborted) {
        presets.value = list
        presetsLoadedFor.value = orgId
      }
    } catch (reason) {
      if (!controller.signal.aborted) presetsError.value = jobCreateErrorMessage(reason)
    } finally {
      if (!controller.signal.aborted) presetsLoading.value = false
    }
  }

  async function refreshDrafts() {
    const actor = session.value
    if (!client || !actor) return
    draftAbort?.abort()
    const controller = new AbortController()
    draftAbort = controller
    draftsLoading.value = true
    draftsError.value = ''
    const rpc = createScopedSessionRpc(client, actor, controller.signal)
    try {
      const rows = await listOfferCreatorDrafts(rpc, options.courseRunId() || null)
      if (!controller.signal.aborted) creatorDrafts.value = rows
    } catch (reason) {
      if (!controller.signal.aborted) draftsError.value = jobCreateErrorMessage(reason)
    } finally {
      if (!controller.signal.aborted) draftsLoading.value = false
    }
  }

  async function loadDraftById(draftId: string) {
    const actor = session.value
    if (!client || !actor || !draftId) return
    draftAbort?.abort()
    const controller = new AbortController()
    draftAbort = controller
    draftsBusy.value = true
    draftsError.value = ''
    draftsNotice.value = ''
    const rpc = createScopedSessionRpc(client, actor, controller.signal)
    try {
      const loaded = await loadOfferCreatorDraft(rpc, options.courseRunId() || null, draftId)
      if (controller.signal.aborted) return
      if (!loaded || loaded.state !== 'editing' || !loaded.payload) {
        draftsError.value = 'Entwurf konnte nicht geladen werden oder wurde bereits abgeschlossen.'
        return
      }
      const applied = applyOfferCreatorDraftPayload(draft.value, loaded.payload)
      draft.value = applied.draft
      activeDraftId.value = loaded.id
      activeDraftRevision.value = loaded.revision
      selectedDraftId.value = loaded.id
      draftsNotice.value = `Entwurf „${loaded.title || 'Ohne Titel'}“ geladen.`
      if (applied.presetId && showPresets.value) {
        await ensurePresets()
        const match = presets.value.find((preset) => preset.id === applied.presetId)
        if (match) {
          selectedPresetId.value = match.id
          appliedPreset.value = match
        }
      }
    } catch (reason) {
      if (!controller.signal.aborted) draftsError.value = jobCreateErrorMessage(reason)
    } finally {
      if (!controller.signal.aborted) draftsBusy.value = false
    }
  }

  async function saveDraft() {
    const actor = session.value
    if (!client || !actor || !ready.value || draftsBusy.value) return
    draftAbort?.abort()
    const controller = new AbortController()
    draftAbort = controller
    draftsBusy.value = true
    draftsError.value = ''
    draftsNotice.value = ''
    const targetId = activeDraftId.value || safeRandomUuid()
    const expectedRevision = activeDraftId.value ? activeDraftRevision.value : 0
    const rpc = createScopedSessionRpc(client, actor, controller.signal)
    try {
      const payload = serializeOfferCreatorDraft(
        draft.value,
        appliedPreset.value,
        runDefaults.value?.source_revision ?? null,
      )
      const saved = await saveOfferCreatorDraft(rpc, {
        courseRunId: options.courseRunId() || null,
        draftId: targetId,
        expectedRevision,
        payload,
      })
      if (controller.signal.aborted) return
      activeDraftId.value = saved.id
      activeDraftRevision.value = saved.revision
      selectedDraftId.value = saved.id
      draftsNotice.value = `Entwurf gespeichert (Rev. ${saved.revision}).`
      await refreshDrafts()
    } catch (reason) {
      if (!controller.signal.aborted) draftsError.value = jobCreateErrorMessage(reason)
    } finally {
      if (!controller.signal.aborted) draftsBusy.value = false
    }
  }

  async function duplicateDraft() {
    const actor = session.value
    if (!client || !actor || !activeDraftId.value || draftsBusy.value) return
    draftAbort?.abort()
    const controller = new AbortController()
    draftAbort = controller
    draftsBusy.value = true
    draftsError.value = ''
    draftsNotice.value = ''
    const rpc = createScopedSessionRpc(client, actor, controller.signal)
    try {
      const copied = await duplicateOfferCreatorDraft(rpc, {
        courseRunId: options.courseRunId() || null,
        draftId: activeDraftId.value,
        expectedRevision: activeDraftRevision.value,
        newDraftId: safeRandomUuid(),
      })
      if (controller.signal.aborted) return
      activeDraftId.value = copied.id
      activeDraftRevision.value = copied.revision
      selectedDraftId.value = copied.id
      draftsNotice.value = `Entwurf dupliziert (Rev. ${copied.revision}).`
      await refreshDrafts()
    } catch (reason) {
      if (!controller.signal.aborted) draftsError.value = jobCreateErrorMessage(reason)
    } finally {
      if (!controller.signal.aborted) draftsBusy.value = false
    }
  }

  async function discardDraft() {
    const actor = session.value
    if (!client || !actor || !activeDraftId.value || draftsBusy.value) return
    draftAbort?.abort()
    const controller = new AbortController()
    draftAbort = controller
    draftsBusy.value = true
    draftsError.value = ''
    draftsNotice.value = ''
    const rpc = createScopedSessionRpc(client, actor, controller.signal)
    try {
      await discardOfferCreatorDraft(rpc, {
        courseRunId: options.courseRunId() || null,
        draftId: activeDraftId.value,
        expectedRevision: activeDraftRevision.value,
      })
      if (controller.signal.aborted) return
      activeDraftId.value = ''
      activeDraftRevision.value = 0
      selectedDraftId.value = ''
      draftsNotice.value = 'Entwurf verworfen.'
      await refreshDrafts()
    } catch (reason) {
      if (!controller.signal.aborted) draftsError.value = jobCreateErrorMessage(reason)
    } finally {
      if (!controller.signal.aborted) draftsBusy.value = false
    }
  }

  function clearActiveDraft() {
    activeDraftId.value = ''
    activeDraftRevision.value = 0
    selectedDraftId.value = ''
    draftsNotice.value = ''
    draftsError.value = ''
  }

  function onApplyPreset(preset: CommercialPreset) {
    appliedPreset.value = preset
    draft.value.currency = preset.currency
    if (preset.rate_unit) draft.value.rateUnit = preset.rate_unit
    if (preset.base_rate) {
      draft.value.rate = preset.base_rate
      if (preset.rate_unit === 'fixed_total') draft.value.total = preset.base_rate
    }
    formError.value = ''
  }

  function onClearPreset() {
    appliedPreset.value = null
    selectedPresetId.value = ''
  }

  function applySuggestedTotal() {
    if (estimatedTotal.value !== null) draft.value.total = String(estimatedTotal.value)
  }

  function toggleTopic(topicId: string) {
    const current = draft.value.topicIds
    draft.value.topicIds = current.includes(topicId)
      ? current.filter((id) => id !== topicId)
      : current.length < 20
        ? [...current, topicId]
        : current
  }

  function setCreationMode(value: unknown) {
    if (value === 'capacity' || value === 'standard' || value === 'commission') {
      draft.value.creationMode = value
      if (value === 'standard') {
        draft.value.ownLecturersOnly = false
        appliedPreset.value = null
        selectedPresetId.value = ''
      }
    }
  }
  function setCurrency(value: unknown) {
    if (value === 'EUR' || value === 'AUD' || value === 'USD' || value === 'CHF') {
      draft.value.currency = value as JobCreateCurrency
      if (appliedPreset.value && appliedPreset.value.currency !== value) {
        appliedPreset.value = null
        selectedPresetId.value = ''
      }
    }
  }
  function setRateUnit(value: unknown) {
    if (
      value === 'fixed_total' ||
      value === 'per_day' ||
      value === 'per_hour' ||
      value === 'per_teaching_unit'
    ) {
      draft.value.rateUnit = value as JobCreateRateUnit
    }
  }
  function setDelivery(value: unknown) {
    if (value === 'online' || value === 'onsite') draft.value.deliveryType = value as JobCreateDelivery
  }
  function setStatus(value: unknown) {
    if (value === 'draft' || value === 'published') draft.value.status = value as JobCreateStatus
  }
  function setShareMode(value: unknown) {
    if (value === 'default' || value === 'percent' || value === 'daily' || value === 'fixed') {
      draft.value.shareMode = value as JobCreateShareMode
      if (value === 'default') draft.value.shareValue = ''
    }
  }

  async function submit() {
    const actor = session.value
    if (!client || !authenticated.value || !actor || !ready.value || saving.value) return
    formError.value = ''
    let prepared
    try {
      prepared = runDefaults.value
        ? buildCourseRunJobRequest(draft.value, runDefaults.value, access.value, appliedPreset.value)
        : buildStandaloneJobRequest(draft.value, access.value)
    } catch (reason) {
      formError.value = jobCreateErrorMessage(reason)
      return
    }
    submitAbort?.abort()
    const controller = new AbortController()
    submitAbort = controller
    saving.value = true
    const rpc = createScopedSessionRpc(client, actor, controller.signal)
    try {
      const jobId = await submitJobCreateRequest(rpc, prepared, attemptKey)
      if (controller.signal.aborted) return
      attemptKey = retries()
      resetDraftState()
      invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
      options.onCreated(jobId)
      options.onClose()
    } catch (reason) {
      if (!controller.signal.aborted) formError.value = jobCreateErrorMessage(reason)
    } finally {
      if (!controller.signal.aborted) saving.value = false
    }
  }

  function dispose() {
    loadAbort?.abort()
    presetAbort?.abort()
    draftAbort?.abort()
    submitAbort?.abort()
  }

  return {
    loadState,
    ready,
    saving,
    formError,
    reloadTick,
    runDefaults,
    companies,
    topics,
    draft,
    presets,
    presetsLoading,
    presetsError,
    selectedPresetId,
    appliedPreset,
    creatorDrafts,
    selectedDraftId,
    activeDraftId,
    activeDraftRevision,
    draftsLoading,
    draftsBusy,
    draftsError,
    draftsNotice,
    isCourseRun,
    showGrossMode,
    showPresets,
    creationMode,
    creationModeItems,
    shareModeItems,
    companyItems,
    estimatedTotal,
    quotePreview,
    ensurePresets,
    refreshDrafts,
    loadDraftById,
    saveDraft,
    duplicateDraft,
    discardDraft,
    clearActiveDraft,
    onApplyPreset,
    onClearPreset,
    applySuggestedTotal,
    toggleTopic,
    setCreationMode,
    setCurrency,
    setRateUnit,
    setDelivery,
    setStatus,
    setShareMode,
    submit,
    dispose,
  }
}
