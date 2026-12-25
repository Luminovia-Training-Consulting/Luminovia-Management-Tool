import type { TableColumn } from '@nuxt/ui'
import { computed, ref, shallowRef, watch } from 'vue'
import { money } from '~/lib/finance'
import { formatDateTimeDe } from '~/lib/format-cache'
import { createScopedSessionRpc } from '~/lib/order-request'
import { invalidateDomainQueries } from '~/lib/query-client'
import { accessDenied, type ScopedRpc } from '~/lib/scoped-rpc'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import {
  allowsSessionRates,
  applyPreset,
  archivePreset,
  basisNames,
  blankLine,
  buildBreakdownRows,
  commissionTreatments,
  componentBases,
  componentKinds,
  confirmOffer,
  initialPlan,
  kindNames,
  listPresets,
  normalizedPlan,
  physicalBases,
  readOfferCompensation,
  reviewOffer,
  savePreset,
  treatmentNames,
  usesAgreedRate,
  usesManualQuantity,
  type CommercialPreset,
  type Offer,
  type ReviewedOffer,
  type TrainingBreakdownRow,
  type TrainingComponent,
  type TrainingPlan,
} from '~/lib/training-price'
import type { Session, SupabaseClient } from '@supabase/supabase-js'

export const breakdownColumns: TableColumn<TrainingBreakdownRow>[] = [
  { accessorKey: 'label', header: 'Baustein' },
  { accessorKey: 'units', header: 'Menge' },
  { accessorKey: 'customer', header: 'Kunde' },
  { accessorKey: 'lecturer', header: 'Dozent:in' },
  { accessorKey: 'platform', header: 'Plattform' },
]

export const kindItems: PortalSelectItem[] = componentKinds.map((kind) => selectItem(kindNames[kind], kind))
export const allBasisItems: PortalSelectItem[] = componentBases.map((basis) =>
  selectItem(basisNames[basis], basis),
)
export const physicalBasisItems: PortalSelectItem[] = physicalBases.map((basis) =>
  selectItem(basisNames[basis], basis),
)
export const treatmentItems: PortalSelectItem[] = commissionTreatments.map((treatment) =>
  selectItem(treatmentNames[treatment], treatment),
)

export function componentNeedsReason(line: TrainingComponent): boolean {
  return (
    usesAgreedRate(line.treatment) ||
    usesManualQuantity(line.basis) ||
    (allowsSessionRates(line) && Object.values(line.session_rates ?? {}).some((value) => value.trim()))
  )
}

export function patchTrainingLine(
  line: TrainingComponent,
  patch: Partial<TrainingComponent>,
): TrainingComponent {
  const next: TrainingComponent = { ...line, ...patch }
  if (next.kind === 'on_site' && !physicalBases.some((basis) => basis === next.basis)) {
    next.basis = 'physical_day'
  }
  if (!usesManualQuantity(next.basis)) delete next.quantity
  if (!usesAgreedRate(next.treatment)) delete next.agreed_rate
  if (!allowsSessionRates(next)) delete next.session_rates
  return next
}

export function commercialErrorText(reason: unknown, fallback: string): string {
  const code = typeof reason === 'object' && reason !== null && 'code' in reason ? String(reason.code) : ''
  if (accessDenied(reason)) return 'Keine Berechtigung für diese Vergütungsaktion.'
  if (code === '409' || code === '40001' || code === 'PT409') {
    return 'Der Stand hat sich inzwischen geändert. Bitte neu laden und erneut prüfen.'
  }
  if (reason instanceof Error && reason.message === 'preset_currency') {
    return 'Diese Vorlage gilt für eine andere Währung.'
  }
  if (reason instanceof Error && reason.message === 'review_required') {
    return 'Bitte die Beträge nach jeder Änderung zuerst erneut prüfen.'
  }
  return fallback
}

export interface CommercialSessionSource {
  client: SupabaseClient | null | undefined
  session: () => Session | null
  authenticated: () => boolean
  jobId: () => string
  zone: () => string
  onSaved: () => void
}

/** Manages isolated offer and preset RPC state so preset errors never reset the loaded offer. */
export function createTrainingCommercialState(source: CommercialSessionSource) {
  const open = ref(false)
  const editing = ref(false)
  const savedNotice = ref(false)
  const offer = shallowRef<Offer | null | undefined>(undefined)
  const loadState = ref<'loading' | 'denied' | 'unavailable'>('loading')
  const busy = ref(false)
  const draft = ref<TrainingPlan>()
  const reviewed = shallowRef<ReviewedOffer>()
  const formError = ref('')
  const reloadTick = ref(0)

  const presetsLoadedFor = ref('')
  const presets = shallowRef<CommercialPreset[]>([])
  const presetsLoading = ref(false)
  const presetsError = ref('')
  const presetBusy = ref(false)
  const selectedPresetId = ref('')
  const presetName = ref('')
  const appliedPresetName = ref('')
  const presetFeedback = ref<{ tone: 'success' | 'error'; message: string }>()
  const unitNumberFormat = new Intl.NumberFormat('de-DE', { maximumFractionDigits: 4 })

  let offerAbort: AbortController | undefined
  let presetAbort: AbortController | undefined

  function currentRpc(controller: AbortController): ScopedRpc | undefined {
    const actor = source.session()
    if (!source.client || !source.authenticated() || !actor) return undefined
    return createScopedSessionRpc(source.client, actor, controller.signal)
  }

  function dispose() {
    offerAbort?.abort()
    presetAbort?.abort()
  }

  async function loadOffer() {
    offerAbort?.abort()
    if (!open.value) return
    const controller = new AbortController()
    offerAbort = controller
    const rpc = currentRpc(controller)
    if (!rpc) {
      offer.value = undefined
      loadState.value = 'denied'
      return
    }
    loadState.value = 'loading'
    editing.value = false
    draft.value = undefined
    reviewed.value = undefined
    formError.value = ''
    appliedPresetName.value = ''
    presetFeedback.value = undefined
    try {
      const result = await readOfferCompensation(rpc, source.jobId())
      if (!controller.signal.aborted) offer.value = result
    } catch (reason) {
      if (!controller.signal.aborted) {
        offer.value = undefined
        loadState.value = accessDenied(reason) ? 'denied' : 'unavailable'
      }
    }
  }

  watch([open, source.jobId, () => source.session()?.user.id, reloadTick], () => void loadOffer(), {
    immediate: true,
    flush: 'sync',
  })

  const physicalSessions = computed(() => offer.value?.sessions.filter((slot) => slot.physical) ?? [])
  const draftSignature = computed(() => {
    if (!offer.value || !draft.value) return ''
    try {
      return JSON.stringify([
        offer.value.job_id,
        offer.value.terms_version,
        offer.value.organisation_id,
        offer.value.currency,
        normalizedPlan(offer.value, draft.value),
      ])
    } catch {
      return ''
    }
  })
  const reviewMatches = computed(() =>
    Boolean(reviewed.value && draftSignature.value && reviewed.value.signature === draftSignature.value),
  )
  const canSavePreset = computed(
    () => reviewMatches.value && Boolean(draft.value?.configuration.components.length),
  )
  const formatAmount = (value: number) => money(value, offer.value?.currency ?? 'EUR')
  const formatSlot = (value: string) => formatDateTimeDe(value, source.zone())
  const rowsFor = (projection: NonNullable<Offer['preview']>) =>
    buildBreakdownRows(projection, unitNumberFormat)

  function startEdit() {
    if (!offer.value?.editable) return
    savedNotice.value = false
    formError.value = ''
    presetFeedback.value = undefined
    appliedPresetName.value = ''
    reviewed.value = undefined
    draft.value = initialPlan(offer.value)
    editing.value = true
  }

  function closeEdit() {
    editing.value = false
    draft.value = undefined
    reviewed.value = undefined
    formError.value = ''
    presetFeedback.value = undefined
  }

  async function ensurePresets(force = false) {
    const orgId = offer.value?.organisation_id
    if (!orgId || (!force && presetsLoadedFor.value === orgId) || presetsLoading.value) return
    presetAbort?.abort()
    const controller = new AbortController()
    presetAbort = controller
    const rpc = currentRpc(controller)
    if (!rpc) return
    presetsLoading.value = true
    presetsError.value = ''
    try {
      const list = await listPresets(rpc, orgId)
      if (!controller.signal.aborted) {
        presets.value = list
        presetsLoadedFor.value = orgId
      }
    } catch (reason) {
      if (!controller.signal.aborted) {
        presetsError.value = commercialErrorText(reason, 'Kundenvorlagen konnten nicht geladen werden.')
      }
    } finally {
      if (!controller.signal.aborted) presetsLoading.value = false
    }
  }

  function addLine() {
    if (!draft.value || draft.value.configuration.components.length >= 24) return
    draft.value.configuration.components = [...draft.value.configuration.components, blankLine()]
    reviewed.value = undefined
  }

  function removeLine(index: number) {
    if (!draft.value) return
    draft.value.configuration.components = draft.value.configuration.components.filter((_, i) => i !== index)
    reviewed.value = undefined
  }

  function updateLine(index: number, patch: Partial<TrainingComponent>) {
    if (!draft.value) return
    draft.value.configuration.components = draft.value.configuration.components.map((line, i) =>
      i === index ? patchTrainingLine(line, patch) : line,
    )
    reviewed.value = undefined
    formError.value = ''
  }

  function updateSessionRate(index: number, sessionId: string, raw: string) {
    const current = draft.value?.configuration.components[index]
    if (!current) return
    const nextRates = { ...(current.session_rates ?? {}) }
    if (raw.trim()) nextRates[sessionId] = raw
    else delete nextRates[sessionId]
    updateLine(index, { session_rates: Object.keys(nextRates).length ? nextRates : undefined })
  }

  function updateBreak(sessionId: string, raw: string | number | undefined) {
    if (!draft.value) return
    const minutes = Number(raw ?? 0)
    const next = { ...draft.value.unpaid_breaks }
    if (Number.isFinite(minutes) && minutes > 0) next[sessionId] = Math.trunc(minutes)
    else delete next[sessionId]
    draft.value.unpaid_breaks = next
    reviewed.value = undefined
  }

  function onApplyPreset(preset: CommercialPreset) {
    if (!offer.value || !draft.value) return
    try {
      draft.value = applyPreset(offer.value, draft.value, preset)
      appliedPresetName.value = preset.name
      reviewed.value = undefined
      formError.value = ''
      presetFeedback.value = undefined
    } catch (reason) {
      presetFeedback.value = {
        tone: 'error',
        message: commercialErrorText(reason, 'Vorlage konnte nicht übernommen werden.'),
      }
    }
  }

  function onClearPreset() {
    appliedPresetName.value = ''
    selectedPresetId.value = ''
  }

  async function onSavePreset(name: string, existing?: CommercialPreset) {
    if (!offer.value || !draft.value || !reviewed.value || presetBusy.value) return
    const controller = new AbortController()
    presetAbort?.abort()
    presetAbort = controller
    const rpc = currentRpc(controller)
    if (!rpc) return
    presetBusy.value = true
    presetFeedback.value = undefined
    try {
      const saved = await savePreset(rpc, offer.value, draft.value, reviewed.value, name, existing)
      if (!controller.signal.aborted) {
        selectedPresetId.value = saved.id
        presetName.value = saved.name
        presets.value = [...presets.value.filter((item) => item.id !== saved.id), saved].sort((a, b) =>
          a.name.localeCompare(b.name, 'de'),
        )
        presetFeedback.value = { tone: 'success', message: 'Kundenvorlage gespeichert.' }
      }
    } catch (reason) {
      if (!controller.signal.aborted) {
        presetFeedback.value = {
          tone: 'error',
          message: commercialErrorText(
            reason,
            'Die Kundenvorlage konnte nicht gespeichert werden. Bitte Name und aktuellen Stand prüfen.',
          ),
        }
      }
    } finally {
      if (!controller.signal.aborted) presetBusy.value = false
    }
  }

  async function onArchivePreset(preset: CommercialPreset) {
    if (!offer.value || presetBusy.value) return
    const controller = new AbortController()
    presetAbort?.abort()
    presetAbort = controller
    const rpc = currentRpc(controller)
    if (!rpc) return
    presetBusy.value = true
    presetFeedback.value = undefined
    try {
      await archivePreset(rpc, offer.value.organisation_id, preset)
      if (!controller.signal.aborted) {
        presets.value = presets.value.filter((item) => item.id !== preset.id)
        selectedPresetId.value = ''
        presetName.value = ''
        presetFeedback.value = { tone: 'success', message: 'Kundenvorlage archiviert.' }
      }
    } catch (reason) {
      if (!controller.signal.aborted) {
        presetFeedback.value = {
          tone: 'error',
          message: commercialErrorText(reason, 'Die Kundenvorlage konnte nicht archiviert werden.'),
        }
      }
    } finally {
      if (!controller.signal.aborted) presetBusy.value = false
    }
  }

  async function onReview() {
    if (!offer.value || !draft.value || busy.value) return
    const controller = new AbortController()
    const rpc = currentRpc(controller)
    if (!rpc) return
    busy.value = true
    formError.value = ''
    try {
      reviewed.value = await reviewOffer(rpc, offer.value, draft.value)
    } catch (reason) {
      formError.value = commercialErrorText(
        reason,
        reason instanceof Error && reason.message
          ? reason.message
          : 'Die Beträge konnten nicht berechnet werden.',
      )
    } finally {
      busy.value = false
    }
  }

  async function onSave() {
    if (!offer.value || !draft.value || !reviewed.value || !reviewMatches.value || busy.value) return
    const controller = new AbortController()
    const rpc = currentRpc(controller)
    if (!rpc) return
    busy.value = true
    formError.value = ''
    try {
      await confirmOffer(rpc, offer.value, draft.value, reviewed.value)
      invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
      editing.value = false
      draft.value = undefined
      reviewed.value = undefined
      savedNotice.value = true
      reloadTick.value++
      source.onSaved()
    } catch (reason) {
      formError.value = commercialErrorText(
        reason,
        'Die Vergütung konnte nicht gespeichert werden. Bitte Angaben und aktuellen Stand prüfen.',
      )
    } finally {
      busy.value = false
    }
  }

  function badgeFor(snapshot: NonNullable<Offer['preview']>) {
    return `${snapshot.teaching_days} U-Tage · ${snapshot.physical_days} Vor-Ort · ${unitNumberFormat.format(snapshot.paid_teaching_minutes)} Min.`
  }

  const projectionCards = computed(() => {
    const current = offer.value
    if (!current) return []
    const cards: Array<{
      key: string
      title: string
      color: 'success' | 'neutral'
      muted: boolean
      badge: string
      rows: TrainingBreakdownRow[]
    }> = current.accepted.map((entry) => ({
      key: `accepted-${entry.claim_id}`,
      title: 'Vereinbarte Vergütung',
      color: 'success',
      muted: true,
      badge: badgeFor(entry.snapshot),
      rows: rowsFor(entry.snapshot),
    }))
    if (!editing.value && current.preview) {
      cards.push({
        key: 'preview',
        title: 'Aktuelle Vorschau',
        color: 'neutral',
        muted: false,
        badge: badgeFor(current.preview),
        rows: rowsFor(current.preview),
      })
    }
    return cards
  })

  const reviewCard = computed(() => {
    if (!reviewMatches.value || !reviewed.value?.preview) return null
    return {
      title: 'Geprüfte Vorschau',
      note: reviewed.value.local
        ? 'Auf Basis des geladenen Angebots berechnet. Beim Speichern wird der aktuelle Stand geprüft.'
        : '',
      badge: badgeFor(reviewed.value.preview),
      rows: rowsFor(reviewed.value.preview),
    }
  })

  function onUnitMinutesChange(value: string | number | undefined) {
    if (!draft.value) return
    draft.value.configuration.unit_minutes = Math.trunc(Number(value || 0))
    reviewed.value = undefined
  }

  return {
    open,
    editing,
    savedNotice,
    offer,
    loadState,
    busy,
    draft,
    reviewed,
    formError,
    reloadTick,
    presets,
    presetsLoading,
    presetsError,
    presetBusy,
    selectedPresetId,
    presetName,
    appliedPresetName,
    presetFeedback,
    unitNumberFormat,
    physicalSessions,
    reviewMatches,
    canSavePreset,
    projectionCards,
    reviewCard,
    onUnitMinutesChange,
    formatAmount,
    formatSlot,
    rowsFor,
    startEdit,
    closeEdit,
    ensurePresets,
    addLine,
    removeLine,
    updateLine,
    updateSessionRate,
    updateBreak,
    onApplyPreset,
    onClearPreset,
    onSavePreset,
    onArchivePreset,
    onReview,
    onSave,
    dispose,
  }
}
