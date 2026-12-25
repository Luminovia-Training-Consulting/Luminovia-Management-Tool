import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import {
  bankQuestionContentSchema,
  importH5pPackageQuestions,
  isQuestionBankConflict,
  loadCourseQuestionBank,
  questionBankPageSize,
  saveCourseQuestionBankAction,
  type BankQuestion,
  type BankQuestionContent,
  type QuestionBankList,
} from '~/lib/question-bank'
import type { H5pImport } from '~/lib/h5p-import-schema'
import { safeRandomUuid } from '~/lib/random-uuid'
import type { TemplateContext } from '~/lib/template-library'

export type QuestionDraft = BankQuestionContent & { id: string; revision: number }

export function createQuestionDraft(question?: BankQuestion): QuestionDraft {
  return question
    ? {
        id: question.id,
        revision: question.revision,
        topic: question.topic,
        difficulty: question.difficulty,
        content: {
          prompt: question.content.prompt,
          options: [...question.content.options],
          correct: question.content.correct,
        },
      }
    : {
        id: safeRandomUuid(),
        revision: 0,
        topic: '',
        difficulty: 'introductory',
        content: { prompt: '', options: ['', ''], correct: 0 },
      }
}

export interface UseCourseQuestionBankOptions {
  ctx: ComputedRef<TemplateContext | undefined>
  runId: ComputedRef<string>
  open: ComputedRef<boolean>
}

export function useCourseQuestionBank(opts: UseCourseQuestionBankOptions) {
  const online = ref(typeof navigator === 'undefined' ? true : navigator.onLine !== false)
  const search = ref('')
  const debouncedSearch = ref('')
  const archived = ref(false)
  const offset = ref(0)
  const reloadTick = ref(0)

  const list = shallowRef<QuestionBankList>()
  const loading = ref(false)
  const loadError = ref(false)

  const draft = ref<QuestionDraft | null>(null)
  const invalid = ref(false)
  const saving = ref(false)
  const saveError = ref(false)
  const conflict = ref(false)
  const savedNotice = ref(false)

  // H5P question import state
  const parseBusy = ref(false)
  const parseErrorReason = ref<'archive' | 'question' | 'license' | ''>('')
  const importPreview = shallowRef<H5pImport | null>(null)
  const importBusy = ref(false)
  const importSaveError = ref(false)
  const importedQuestions = shallowRef<BankQuestion[] | null>(null)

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

  let listController: AbortController | undefined
  let searchTimer: ReturnType<typeof setTimeout> | undefined
  const actionController = new AbortController()
  onScopeDispose(() => {
    if (searchTimer) clearTimeout(searchTimer)
    listController?.abort()
    actionController.abort()
    if (typeof window !== 'undefined') {
      window.removeEventListener('online', onOnline)
      window.removeEventListener('offline', onOffline)
    }
  })

  const canLoad = computed(
    () => opts.open.value && online.value && Boolean(opts.ctx.value) && Boolean(opts.runId.value),
  )

  watch(
    [
      () => opts.ctx.value?.session.user.id ?? '',
      opts.runId,
      opts.open,
      online,
      debouncedSearch,
      archived,
      offset,
      reloadTick,
    ],
    ([actor, run], [prevActor, prevRun], cleanup) => {
      if (actor !== prevActor || run !== prevRun) {
        if (searchTimer) {
          clearTimeout(searchTimer)
          searchTimer = undefined
        }
        if (actor !== prevActor) {
          search.value = ''
          debouncedSearch.value = ''
        }
        list.value = undefined
        draft.value = null
        offset.value = 0
        resetImport()
      }
      listController?.abort()
      if (!canLoad.value || !opts.ctx.value) {
        loading.value = false
        return
      }
      const scope = opts.ctx.value
      const controller = new AbortController()
      listController = controller
      cleanup(() => controller.abort())
      loading.value = true
      loadError.value = false
      void loadCourseQuestionBank(
        scope.client,
        scope.session,
        { runId: run, search: debouncedSearch.value, includeArchived: archived.value, offset: offset.value },
        controller.signal,
      )
        .then((data) => {
          if (!controller.signal.aborted) list.value = data
        })
        .catch(() => {
          if (!controller.signal.aborted) loadError.value = true
        })
        .finally(() => {
          if (!controller.signal.aborted) loading.value = false
        })
    },
    { immediate: true, flush: 'sync' },
  )

  function reload() {
    reloadTick.value++
  }

  function startEdit(question?: BankQuestion) {
    saveError.value = false
    conflict.value = false
    savedNotice.value = false
    invalid.value = false
    draft.value = createQuestionDraft(question)
  }

  function cancelEdit() {
    saveError.value = false
    conflict.value = false
    invalid.value = false
    draft.value = null
  }

  function setSearch(next: string) {
    search.value = next
    offset.value = 0
    if (searchTimer) clearTimeout(searchTimer)
    const normalized = next.trim()
    if (!normalized) {
      debouncedSearch.value = ''
      return
    }
    searchTimer = setTimeout(() => {
      searchTimer = undefined
      debouncedSearch.value = normalized
    }, 250)
  }

  function setArchived(next: boolean) {
    archived.value = next
    offset.value = 0
  }

  function prevPage() {
    offset.value = Math.max(0, offset.value - questionBankPageSize)
  }

  function nextPage() {
    if (list.value?.has_more) offset.value += questionBankPageSize
  }

  async function submitDraft() {
    const scope = opts.ctx.value
    const current = draft.value
    if (!scope || !current || saving.value || conflict.value) return
    const { id, revision, ...candidate } = current
    const parsed = bankQuestionContentSchema.safeParse(candidate)
    invalid.value = !parsed.success
    if (!parsed.success) return
    saving.value = true
    saveError.value = false
    conflict.value = false
    savedNotice.value = false
    try {
      await saveCourseQuestionBankAction(
        scope.client,
        scope.session,
        {
          runId: opts.runId.value,
          action: 'save',
          expectedVersion: revision,
          payload: { id, ...parsed.data },
        },
        actionController.signal,
      )
      if (actionController.signal.aborted) return
      draft.value = null
      offset.value = 0
      savedNotice.value = true
      reload()
    } catch (cause) {
      if (!actionController.signal.aborted) {
        conflict.value = isQuestionBankConflict(cause)
        saveError.value = true
      }
    } finally {
      if (!actionController.signal.aborted) saving.value = false
    }
  }

  async function toggleArchived(question: BankQuestion) {
    const scope = opts.ctx.value
    if (!scope || saving.value) return
    saving.value = true
    saveError.value = false
    conflict.value = false
    savedNotice.value = false
    try {
      await saveCourseQuestionBankAction(
        scope.client,
        scope.session,
        {
          runId: opts.runId.value,
          action: 'set_archived',
          expectedVersion: question.revision,
          payload: { id: question.id, archived: !question.archived },
        },
        actionController.signal,
      )
      if (actionController.signal.aborted) return
      savedNotice.value = true
      reload()
    } catch (cause) {
      if (!actionController.signal.aborted) {
        conflict.value = isQuestionBankConflict(cause)
        saveError.value = true
      }
    } finally {
      if (!actionController.signal.aborted) saving.value = false
    }
  }

  function resetImport() {
    parseErrorReason.value = ''
    importPreview.value = null
    importSaveError.value = false
    importedQuestions.value = null
  }

  async function parseH5pFile(file: File) {
    resetImport()
    parseBusy.value = true
    try {
      const parser = await import('~/lib/h5p-import')
      importPreview.value = await parser.readH5pPackage(file)
    } catch (cause) {
      const reason = cause && typeof cause === 'object' && 'reason' in cause ? cause.reason : 'archive'
      parseErrorReason.value = reason === 'question' || reason === 'license' ? reason : 'archive'
    } finally {
      parseBusy.value = false
    }
  }

  async function saveImportedPackage() {
    const scope = opts.ctx.value
    const pkg = importPreview.value
    if (!scope || !pkg || importBusy.value) return
    importBusy.value = true
    importSaveError.value = false
    try {
      const questions = await importH5pPackageQuestions(
        scope.client,
        scope.session,
        opts.runId.value,
        pkg,
        actionController.signal,
      )
      if (actionController.signal.aborted) return
      importedQuestions.value = questions
      reload()
    } catch {
      if (!actionController.signal.aborted) importSaveError.value = true
    } finally {
      if (!actionController.signal.aborted) importBusy.value = false
    }
  }

  return {
    online,
    search,
    archived,
    offset,
    list,
    loading,
    loadError,
    draft,
    invalid,
    saving,
    saveError,
    conflict,
    savedNotice,
    parseBusy,
    parseErrorReason,
    importPreview,
    importBusy,
    importSaveError,
    importedQuestions,
    reload,
    startEdit,
    cancelEdit,
    setSearch,
    setArchived,
    prevPage,
    nextPage,
    submitDraft,
    toggleArchived,
    resetImport,
    parseH5pFile,
    saveImportedPackage,
  }
}
