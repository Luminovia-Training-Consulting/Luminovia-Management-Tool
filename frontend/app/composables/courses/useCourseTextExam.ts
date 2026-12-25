import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import {
  exportTextExamGrades,
  isExamConflictError,
  readTextExamState,
  runTextExamAction,
  type TextExamActionPayload,
  type TextExamState,
} from '~/lib/course-exams'
import { invalidateDomainQueries } from '~/lib/query-client'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'

export interface UseCourseTextExamOptions {
  ctx: ComputedRef<WorkspaceContext>
  room: ComputedRef<CourseWorkspace>
  disabled: ComputedRef<boolean>
}

export function useCourseTextExam(options: UseCourseTextExamOptions) {
  const { ctx, room, disabled } = options
  const state = shallowRef<TextExamState | null>(null)
  const loadedAt = ref(Date.now())
  const nowTick = ref(Date.now())
  const revision = ref<number | undefined>()
  const learnerId = ref('')
  const offset = ref(0)
  const loading = ref(false)
  const busy = ref(false)
  const exporting = ref(false)
  const error = ref('')
  const notice = ref('')
  const conflict = ref(false)
  const reloadTick = ref(0)

  const timer = setInterval(() => {
    nowTick.value = Date.now()
  }, 1000)
  onScopeDispose(() => clearInterval(timer))

  const serverNowMs = computed(() => {
    const raw = state.value?.now
    if (!raw) return nowTick.value
    return Date.parse(raw) + Math.max(0, nowTick.value - loadedAt.value)
  })

  async function load() {
    const scope = ctx.value
    if (scope.signal.aborted) return
    loading.value = true
    error.value = ''
    try {
      const next = await readTextExamState(scope, room.value.id, {
        revision: revision.value ?? null,
        learnerId: learnerId.value || null,
        offset: offset.value,
      })
      if (!scope.signal.aborted) {
        state.value = next
        loadedAt.value = Date.now()
        nowTick.value = loadedAt.value
      }
    } catch {
      if (!scope.signal.aborted) {
        error.value = 'Freitextprüfung konnte nicht geladen werden.'
      }
    } finally {
      if (!scope.signal.aborted) loading.value = false
    }
  }

  async function performAction(action: TextExamActionPayload, successMessage: string): Promise<boolean> {
    if (disabled.value || busy.value || !state.value?.can_write || ctx.value.signal.aborted) {
      return false
    }
    busy.value = true
    error.value = ''
    notice.value = ''
    conflict.value = false
    try {
      await runTextExamAction(ctx.value, room.value.id, action)
      if (ctx.value.signal.aborted) return false
      notice.value = successMessage
      invalidateDomainQueries(
        `course-detail:${room.value.id}`,
        'course-readiness-batch:',
        'course-gradebook:',
      )
      await load()
      return true
    } catch (err) {
      if (ctx.value.signal.aborted) return false
      if (isExamConflictError(err)) {
        conflict.value = true
        error.value = 'Der Stand der Prüfung wurde geändert. Bitte lade die aktuellen Daten neu.'
      } else {
        error.value = 'Änderung konnte nicht bestätigt werden. Bitte Eingaben und Fristen prüfen.'
      }
      return false
    } finally {
      if (!ctx.value.signal.aborted) busy.value = false
    }
  }

  async function exportGradesCsv(paperRevision: number) {
    if (exporting.value || ctx.value.signal.aborted) return
    exporting.value = true
    error.value = ''
    try {
      await exportTextExamGrades(ctx.value, room.value.id, paperRevision)
      if (!ctx.value.signal.aborted) notice.value = 'Prüfungsnoten exportiert.'
    } catch {
      if (!ctx.value.signal.aborted) error.value = 'Prüfungsnoten konnten nicht exportiert werden.'
    } finally {
      if (!ctx.value.signal.aborted) exporting.value = false
    }
  }

  function selectVersion(next: number | undefined) {
    revision.value = next
    offset.value = 0
    learnerId.value = ''
  }

  function selectLearner(next: string) {
    learnerId.value = next
  }

  function setOffset(next: number) {
    offset.value = Math.max(0, next)
    learnerId.value = ''
  }

  function refresh() {
    conflict.value = false
    error.value = ''
    notice.value = ''
    reloadTick.value++
  }

  watch(
    [() => room.value.id, () => ctx.value.session.user.id, revision, learnerId, offset, reloadTick],
    () => {
      void load()
    },
    { immediate: true },
  )

  return {
    state,
    serverNowMs,
    revision,
    learnerId,
    offset,
    loading,
    busy,
    exporting,
    error,
    notice,
    conflict,
    load,
    performAction,
    exportGradesCsv,
    selectVersion,
    selectLearner,
    setOffset,
    refresh,
  }
}
