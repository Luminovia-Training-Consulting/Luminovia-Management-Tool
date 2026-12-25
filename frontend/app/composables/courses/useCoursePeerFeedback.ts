import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import {
  buildPeerFeedbackPayload,
  computePeerScoreSummary,
  downloadPeerFeedbackAttachment,
  isPeerFeedbackConflict,
  isValidPeerAttachmentFile,
  loadPeerFeedback,
  nextPeerRoundNumber,
  peerStageLabels,
  runPeerFeedbackAction,
  toPeerRequestContext,
  uploadPeerFeedbackAttachment,
  type PeerAttachment,
  type PeerFeedbackAction,
  type PeerFeedbackContext,
  type PeerFeedbackState,
} from '~/lib/course-peer-feedback'
import { safeRandomUuid } from '~/lib/random-uuid'
import { EMPTY_SELECT_VALUE, fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'

export interface UseCoursePeerFeedbackOptions {
  ctx: ComputedRef<PeerFeedbackContext | undefined>
  course: ComputedRef<string>
  staff: ComputedRef<boolean>
}

export interface PeerFeedbackCommand {
  action: PeerFeedbackAction
  payload?: Record<string, unknown>
  upload?: { file: File; request: string }
}

export function useCoursePeerFeedback(opts: UseCoursePeerFeedbackOptions) {
  const open = ref(false)
  const online = ref(typeof navigator === 'undefined' ? true : navigator.onLine !== false)
  const selectedRound = ref<number | null>(null)
  const state = shallowRef<PeerFeedbackState | null>(null)
  const loading = ref(false)
  const loadError = ref(false)
  const pending = ref(false)
  const downloadingId = ref('')
  const downloadError = ref('')
  const savedNotice = ref(false)
  const actionError = ref(false)
  const conflict = ref(false)

  // Local form drafts
  const promptDraft = ref('')
  const assignmentKey = ref(EMPTY_SELECT_VALUE)
  const scoredDraft = ref(false)
  const entryDraft = ref('')
  const entryUpload = shallowRef<{ file: File; request: string } | undefined>()
  const removeAttachment = ref(false)
  const feedbackDraft = ref('')
  const scoreDrafts = ref<Record<number, number>>({})
  const disputeDraft = ref('')
  const resolveReviewId = ref('')
  const resolveDraft = ref('')
  const resolveKeep = ref(false)

  let readController: AbortController | undefined
  let writeController: AbortController | undefined
  let downloadController: AbortController | undefined

  const onOnline = () => {
    online.value = true
  }
  const onOffline = () => {
    online.value = false
  }
  if (typeof window !== 'undefined') {
    window.addEventListener('online', onOnline)
    window.addEventListener('offline', onOffline)
  }

  onScopeDispose(() => {
    readController?.abort()
    writeController?.abort()
    downloadController?.abort()
    if (typeof window !== 'undefined') {
      window.removeEventListener('online', onOnline)
      window.removeEventListener('offline', onOffline)
    }
  })

  const roundItems = computed<PortalSelectItem[]>(() =>
    (state.value?.rounds ?? []).map(({ number, prompt, stage }, index) =>
      selectItem(
        `Runde ${number} · ${peerStageLabels[stage]} · ${prompt}`,
        index === 0 ? '' : String(number),
      ),
    ),
  )

  const selectedRoundValue = computed(() =>
    selectedRound.value === null ? EMPTY_SELECT_VALUE : String(selectedRound.value),
  )

  const selectedAssignment = computed(() =>
    state.value?.available_assignments.find(({ id, version }) => `${id}:${version}` === assignmentKey.value),
  )

  const assignmentStale = computed(
    () => assignmentKey.value !== EMPTY_SELECT_VALUE && !selectedAssignment.value,
  )

  const assignmentItems = computed<PortalSelectItem[]>(() => {
    const items: PortalSelectItem[] = [selectItem('Ohne Aufgabenkriterien', '')]
    if (assignmentStale.value) {
      items.push({
        label: 'Aufgabenversion geändert. Bitte neu auswählen.',
        value: assignmentKey.value,
        disabled: true,
      })
    }
    for (const option of state.value?.available_assignments ?? []) {
      items.push({
        label: `${option.title} · Version ${option.version}`,
        value: `${option.id}:${option.version}`,
      })
    }
    return items
  })

  const entryUploadInvalid = computed(() =>
    Boolean(entryUpload.value && !isValidPeerAttachmentFile(entryUpload.value.file)),
  )

  const approvedEntryCount = computed(
    () => (state.value?.entries ?? []).filter((entry) => entry.approved).length,
  )
  const hasApprovedReview = computed(() => (state.value?.reviews ?? []).some((review) => review.approved))
  const canOpenNextRound = computed(() =>
    Boolean(
      opts.staff.value &&
      state.value?.can_moderate &&
      state.value.stage === 'released' &&
      state.value.round_number === state.value.rounds[0]?.number,
    ),
  )

  const missingRubricScore = computed(() =>
    Boolean(state.value?.scoring_rubric?.some((_, index) => scoreDrafts.value[index] === undefined)),
  )

  function rubricLevelItems(index: number): PortalSelectItem[] {
    const criterion = state.value?.scoring_rubric?.[index]
    if (!criterion) return []
    return criterion.levels.map((level) => ({
      label: `${level.label} · ${level.points} Punkte`,
      value: String(level.points),
    }))
  }

  function setScoreDraft(index: number, raw: unknown) {
    const value = Number(raw)
    if (Number.isFinite(value)) {
      scoreDrafts.value = { ...scoreDrafts.value, [index]: value }
    }
  }

  function scoreSummary(scores: number[] | null) {
    return computePeerScoreSummary(state.value?.scoring_rubric ?? null, scores)
  }

  function resetDrafts(data: PeerFeedbackState | null) {
    entryDraft.value = data?.own_entry?.body ?? ''
    entryUpload.value = undefined
    removeAttachment.value = false
    feedbackDraft.value = ''
    scoreDrafts.value = {}
    disputeDraft.value = ''
    promptDraft.value = ''
    assignmentKey.value = EMPTY_SELECT_VALUE
    scoredDraft.value = false
    resolveReviewId.value = ''
    resolveDraft.value = ''
    resolveKeep.value = false
  }

  function clearFeedbackFlags() {
    savedNotice.value = false
    actionError.value = false
    conflict.value = false
    downloadError.value = ''
  }

  async function load(roundOverride?: number | null) {
    const baseCtx = opts.ctx.value
    const courseId = opts.course.value
    readController?.abort()
    if (!open.value || !online.value || !baseCtx || !courseId) return
    const controller = new AbortController()
    readController = controller
    const reqCtx = toPeerRequestContext({ ...baseCtx, signal: controller.signal })
    loading.value = true
    loadError.value = false
    const targetRound = roundOverride === undefined ? selectedRound.value : roundOverride
    try {
      const next = await loadPeerFeedback(reqCtx, courseId, targetRound)
      if (!controller.signal.aborted) {
        state.value = next
        resetDrafts(next)
      }
    } catch {
      if (!controller.signal.aborted) loadError.value = true
    } finally {
      if (readController === controller) loading.value = false
    }
  }

  function onRoundSelect(raw: unknown) {
    clearFeedbackFlags()
    const parsed = fromSelectValue(raw)
    const next = parsed ? Number(parsed) : null
    selectedRound.value = next !== null && Number.isInteger(next) ? next : null
    void load(selectedRound.value)
  }

  function onAssignmentSelect(raw: unknown) {
    assignmentKey.value = typeof raw === 'string' && raw ? raw : EMPTY_SELECT_VALUE
    scoredDraft.value = false
  }

  function onSelectAttachment(file: File) {
    entryUpload.value = { file, request: safeRandomUuid() }
    removeAttachment.value = false
  }

  async function execute(command: PeerFeedbackCommand) {
    const baseCtx = opts.ctx.value
    const courseId = opts.course.value
    if (!baseCtx || !courseId || !online.value || pending.value) return
    const round = nextPeerRoundNumber(state.value, command.action)
    if (!round) {
      actionError.value = true
      return
    }
    writeController?.abort()
    const controller = new AbortController()
    writeController = controller
    pending.value = true
    clearFeedbackFlags()
    try {
      let attachmentVersion: string | null | undefined =
        command.payload && 'attachment_version' in command.payload
          ? (command.payload.attachment_version as string | null)
          : undefined
      if (command.upload) {
        attachmentVersion = await uploadPeerFeedbackAttachment(
          { ...baseCtx, signal: controller.signal },
          command.upload.file,
          command.upload.request,
        )
      }
      const payload = buildPeerFeedbackPayload(
        command.action,
        round,
        command.payload ?? {},
        attachmentVersion,
      )
      await runPeerFeedbackAction(
        toPeerRequestContext({ ...baseCtx, signal: controller.signal }),
        courseId,
        command.action,
        payload,
      )
      if (!controller.signal.aborted) {
        savedNotice.value = true
        if (command.action === 'open') selectedRound.value = null
        await load(command.action === 'open' ? null : selectedRound.value)
      }
    } catch (error) {
      if (!controller.signal.aborted) {
        conflict.value = isPeerFeedbackConflict(error)
        actionError.value = true
      }
    } finally {
      if (writeController === controller) pending.value = false
    }
  }

  async function download(attachment: PeerAttachment) {
    const baseCtx = opts.ctx.value
    const round = state.value?.round_number
    if (!baseCtx || !round || !online.value || downloadingId.value) return
    downloadController?.abort()
    const controller = new AbortController()
    downloadController = controller
    downloadingId.value = attachment.version_id
    downloadError.value = ''
    try {
      await downloadPeerFeedbackAttachment(
        { ...baseCtx, signal: controller.signal },
        opts.course.value,
        round,
        attachment,
      )
    } catch {
      if (!controller.signal.aborted) {
        downloadError.value = 'Die Datei konnte nicht sicher heruntergeladen werden.'
      }
    } finally {
      if (downloadController === controller) downloadingId.value = ''
    }
  }

  function submitOpenRound() {
    if (assignmentStale.value || promptDraft.value.trim().length < 3) return
    const selected = selectedAssignment.value
    void execute({
      action: 'open',
      payload: {
        body: promptDraft.value,
        ...(selected
          ? {
              assignment_id: selected.id,
              assignment_version: selected.version,
              ...(scoredDraft.value ? { scored: true } : {}),
            }
          : {}),
      },
    })
  }

  function submitEntry() {
    if (entryUploadInvalid.value || entryDraft.value.trim().length < 3) return
    void execute({
      action: 'entry',
      payload: {
        body: entryDraft.value,
        revision: state.value?.own_entry?.revision ?? 0,
        ...(removeAttachment.value && !entryUpload.value ? { attachment_version: null } : {}),
      },
      upload: entryUpload.value,
    })
  }

  function submitFeedback() {
    if (missingRubricScore.value || feedbackDraft.value.trim().length < 3) return
    const rubric = state.value?.scoring_rubric
    void execute({
      action: 'feedback',
      payload: {
        body: feedbackDraft.value,
        ...(rubric ? { scores: rubric.map((_, index) => scoreDrafts.value[index]) } : {}),
      },
    })
  }

  function submitDispute() {
    if (disputeDraft.value.trim().length < 3) return
    void execute({ action: 'dispute', payload: { body: disputeDraft.value } })
  }

  function submitResolve(reviewId: string) {
    if (resolveDraft.value.trim().length < 3) return
    void execute({
      action: 'resolve',
      payload: { id: reviewId, body: resolveDraft.value, keep: resolveKeep.value },
    })
  }

  function reload() {
    clearFeedbackFlags()
    void load(selectedRound.value)
  }

  const nextRoundOpen = ref(false)
  watch(
    () => state.value?.round_number,
    () => {
      nextRoundOpen.value = false
    },
  )

  const showOpenForm = computed(() =>
    Boolean(
      opts.staff.value &&
      state.value?.can_moderate &&
      (!state.value.stage || (canOpenNextRound.value && nextRoundOpen.value)),
    ),
  )

  const alerts = computed(() => {
    const list: Array<{ color: 'success' | 'error'; role: 'status' | 'alert'; text: string }> = []
    if (savedNotice.value) list.push({ color: 'success', role: 'status', text: 'Gespeichert.' })
    if (downloadError.value) list.push({ color: 'error', role: 'alert', text: downloadError.value })
    if (actionError.value) {
      list.push({
        color: 'error',
        role: 'alert',
        text: conflict.value
          ? 'Der Stand der Feedbackrunde hat sich geändert. Lade die aktuelle Ansicht.'
          : 'Speichern fehlgeschlagen.',
      })
    }
    return list
  })

  function scoreLines(scores: number[] | null | undefined): string[] {
    const summary = computePeerScoreSummary(state.value?.scoring_rubric ?? null, scores ?? null)
    if (!summary) return []
    return [
      `${summary.earned} von ${summary.maximum} Punkten`,
      ...summary.rows.map((row) => `${row.criterion} · ${row.level} (${row.points} Punkte)`),
    ]
  }

  function dlLabel(name: string): string {
    return name.endsWith('.pdf') ? 'PDF herunterladen' : 'Textdatei herunterladen'
  }

  function toggleResolve(reviewId: string) {
    resolveReviewId.value = resolveReviewId.value === reviewId ? '' : reviewId
    resolveDraft.value = ''
    resolveKeep.value = false
  }

  const approveEntry = (id: string, revision: number) =>
    void execute({ action: 'approve_entry', payload: { id, revision } })
  const approveFeedback = (id: string) => void execute({ action: 'approve_feedback', payload: { id } })
  const withdrawOwn = () =>
    void execute({ action: 'withdraw', payload: { revision: state.value?.own_entry?.revision ?? 0 } })

  watch([() => opts.course.value, () => opts.ctx.value?.session.user.id], () => {
    readController?.abort()
    writeController?.abort()
    downloadController?.abort()
    state.value = null
    selectedRound.value = null
    loadError.value = false
    clearFeedbackFlags()
    resetDrafts(null)
    if (open.value && online.value) void load(null)
  })

  watch([open, online], ([isOpen, isOnline]) => {
    if (isOpen && isOnline && !state.value && !loading.value) {
      void load(selectedRound.value)
    }
  })

  return {
    open,
    online,
    state,
    loading,
    loadError,
    pending,
    downloadingId,
    downloadError,
    savedNotice,
    actionError,
    conflict,
    alerts,
    nextRoundOpen,
    showOpenForm,
    roundItems,
    selectedRoundValue,
    assignmentKey,
    assignmentItems,
    assignmentStale,
    selectedAssignment,
    promptDraft,
    scoredDraft,
    entryDraft,
    entryUpload,
    entryUploadInvalid,
    removeAttachment,
    feedbackDraft,
    scoreDrafts,
    missingRubricScore,
    disputeDraft,
    resolveReviewId,
    resolveDraft,
    resolveKeep,
    approvedEntryCount,
    hasApprovedReview,
    canOpenNextRound,
    rubricLevelItems,
    setScoreDraft,
    scoreSummary,
    scoreLines,
    dlLabel,
    toggleResolve,
    approveEntry,
    approveFeedback,
    withdrawOwn,
    onRoundSelect,
    onAssignmentSelect,
    onSelectAttachment,
    execute,
    download,
    submitOpenRound,
    submitEntry,
    submitFeedback,
    submitDispute,
    submitResolve,
    reload,
  }
}
