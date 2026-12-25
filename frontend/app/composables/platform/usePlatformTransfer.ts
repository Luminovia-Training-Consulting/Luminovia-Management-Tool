import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import type { AdminContext } from '~/lib/admin'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import { saveJson } from '~/lib/exchange-export'
import {
  availableResources,
  confirmedPlan,
  executePlan,
  findTargets,
  parsePlan,
  planError,
  planFile,
  type Reviewed,
  type Target,
} from '~/lib/platform-transfer'
import { assertCurrent } from '~/lib/portal-setup'
import { resumeTemplate, templateAccess, templateReceipt, type TemplateReceipt } from '~/lib/template-removal'
import type { PlatformAction, PlatformPlan, PlatformPlanResult } from '../../../shared/platform/contracts'
import { resourcePlan } from '../../../shared/platform/resources'
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'

/** Manages JSON platform plan authoring, target search, preview, execution, and export flows. */
export function usePlatformTransfer(baseCtx: AdminContext) {
  const { capabilities } = useInstallation()
  const lms = computed(() => capabilities.value?.lms === true)
  const resources = computed(() => availableResources(lms.value))
  const kind = ref('course_template')
  const selection = computed(() => resources.value.find((r) => r.kind === kind.value) ?? resources.value[0]!)
  const action = ref<PlatformAction>('read')
  const showTarget = computed(() => action.value !== 'create' && !selection.value.singleton)
  const keyword = ref('')
  const target = ref('')
  const hits = shallowRef<Target[]>([])
  const more = ref<string | null>(null)
  const searched = ref(false)
  const source = ref('')
  const issue = shallowRef<ExchangeDiagnostic>()
  const review = shallowRef<Reviewed>()
  const receipt = shallowRef<PlatformPlanResult>()
  const deletion = shallowRef<TemplateReceipt>()
  const confirmation = ref('')
  const busy = ref<'preview' | 'apply' | 'search' | 'read' | 'export' | ''>('')
  const writable = computed(
    () => !!review.value?.document.operations.some((op) => op.action !== 'read') && !receipt.value,
  )
  const deleting = computed(() => review.value?.document.operations[0]?.action === 'delete')
  const confirmable = computed(
    () =>
      !deleting.value ||
      !!(
        review.value?.result.results[0]?.revision &&
        review.value?.result.results[0]?.values?.can_confirm === true &&
        confirmation.value === 'DELETE'
      ),
  )
  const revision = computed(
    () =>
      review.value?.result.results.find(
        (row) =>
          row.kind === selection.value.kind &&
          row.action === 'read' &&
          (row.id === target.value || selection.value.singleton),
      )?.revision,
  )
  const controller = new AbortController()
  const ctx = { ...baseCtx, signal: abortSignalAny([controller.signal, baseCtx.signal]) }
  onScopeDispose(() => controller.abort())
  let previous: { text: string; id: string } | undefined

  function changeSource(text: string) {
    source.value = text
    issue.value = review.value = receipt.value = deletion.value = undefined
    confirmation.value = ''
  }
  function load(doc: PlatformPlan) {
    changeSource(JSON.stringify(doc, null, 2))
  }
  function scaffold() {
    load(
      resourcePlan(
        selection.value,
        action.value,
        showTarget.value ? target.value.trim() || undefined : undefined,
        revision.value,
      ),
    )
  }
  function resetResults() {
    more.value = null
    hits.value = []
    searched.value = false
    target.value = ''
  }
  watch(kind, () => {
    keyword.value = ''
    resetResults()
    action.value = selection.value.actions[0] ?? 'read'
  })
  watch(keyword, resetResults)
  watch(lms, () => {
    if (!resources.value.some((item) => item.kind === kind.value)) kind.value = 'course_template'
    changeSource(source.value)
  })

  async function run(stage: NonNullable<Exclude<typeof busy.value, ''>>, operation: () => Promise<void>) {
    if (busy.value || ctx.signal.aborted) return
    issue.value = undefined
    busy.value = stage
    try {
      await operation()
    } catch (error) {
      if (!ctx.signal.aborted) issue.value = planError(error, stage)
    } finally {
      busy.value = ''
    }
  }
  function search(next = false) {
    void run('search', async () => {
      if (!next) resetResults()
      const res = await findTargets(
        ctx,
        selection.value.targetKind ?? selection.value.kind,
        keyword.value,
        next ? more.value : null,
      )
      const seen = new Set(hits.value.map((row) => row.id))
      hits.value = [...hits.value, ...res.items.filter((row) => !seen.has(row.id))]
      more.value = res.next_cursor === more.value ? null : res.next_cursor
      searched.value = true
    })
  }
  async function preview() {
    if (busy.value) return
    changeSource(source.value)
    let doc: PlatformPlan
    try {
      doc = parsePlan(source.value, lms.value)
    } catch (e) {
      issue.value = planError(e, 'read')
      return
    }
    const text = JSON.stringify(doc)
    if (previous?.text !== text) previous = { text, id: safeRandomUuid() }
    const id = previous.id
    await run('preview', async () => {
      if (doc.operations[0]?.action === 'delete') {
        const rights = await templateAccess(ctx)
        if (!rights.can_admin || !rights.kinds.includes('course_template'))
          throw { code: '42501', status: 403 }
      }
      const result = await executePlan(ctx, doc, id, false)
      if (!ctx.signal.aborted) review.value = { document: doc, id, result }
    })
  }
  async function resume() {
    const op = deletion.value
    if (!op || op.status === 'completed') return
    deletion.value = await resumeTemplate(ctx, op)
  }
  async function apply() {
    const plan = review.value
    if (!plan || !writable.value || !confirmable.value) return
    await run('apply', async () => {
      const doc = confirmedPlan(plan, confirmation.value)
      const result = await executePlan(ctx, doc, plan.id, true)
      if (ctx.signal.aborted) return
      receipt.value = result
      confirmation.value = ''
      const first = doc.operations[0]
      if (first?.action === 'delete' && first.id) {
        deletion.value = templateReceipt(result.results[0]?.values, first.id)
        if (deletion.value.status === 'pending') await resume()
      }
    })
  }
  function selectFile(file: File) {
    changeSource('')
    void run('read', async () => {
      const body = await planFile(file)
      if (!ctx.signal.aborted) changeSource(body)
    })
  }
  function save(value: unknown, label: string) {
    void run('export', async () => {
      await assertCurrent(ctx.client, ctx.session)
      ctx.signal.throwIfAborted()
      saveJson(value, 'luminovia-plattform-' + label + '.json')
    })
  }
  function saveSource() {
    try {
      save(parsePlan(source.value, lms.value), 'plan')
    } catch (e) {
      issue.value = planError(e, 'read')
    }
  }

  return {
    resources,
    kind,
    selection,
    action,
    showTarget,
    keyword,
    target,
    hits,
    more,
    searched,
    source,
    issue,
    review,
    receipt,
    deletion,
    confirmation,
    busy,
    writable,
    deleting,
    confirmable,
    revision,
    changeSource,
    load,
    scaffold,
    run,
    search,
    preview,
    resume,
    apply,
    selectFile,
    save,
    saveSource,
  }
}
