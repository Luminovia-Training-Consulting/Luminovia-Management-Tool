<script setup lang="ts">
import { ArrowLeft } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import JsonEditor from '~/components/molecules/JsonEditor.vue'
import PlatformConfirmControls from '~/components/molecules/PlatformConfirmControls.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import PlatformPlanBuilder from '~/components/organisms/PlatformPlanBuilder.vue'
import PlatformReceipt from '~/components/organisms/PlatformReceipt.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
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
import {
  platformDocumentSchema,
  type PlatformAction,
  type PlatformPlan,
  type PlatformPlanResult,
} from '../../../shared/platform/contracts'
import { linkedPlanExample, publishAssignmentExample, resourcePlan } from '../../../shared/platform/resources'

const props = defineProps<{ ctx: AdminContext }>()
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
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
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
  if (previous?.text !== text) previous = { text, id: crypto.randomUUID() }
  const id = previous.id
  await run('preview', async () => {
    if (doc.operations[0]?.action === 'delete') {
      const rights = await templateAccess(ctx)
      if (!rights.can_admin || !rights.kinds.includes('course_template')) throw { code: '42501', status: 403 }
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
</script>

<template>
  <div class="mx-auto grid min-w-0 max-w-6xl gap-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="text-xl font-semibold">JSON-Import und Export</h2>
        <p class="mt-1 text-sm text-muted-foreground">
          Daten abrufen, Änderungen prüfen und erst nach Bestätigung speichern.
        </p>
      </div>
      <Button variant="outline" as-child
        ><NuxtLink to="/admin/platform"><ArrowLeft aria-hidden="true" />Plattform</NuxtLink></Button
      >
    </header>
    <div class="grid min-w-0 items-start gap-4 lg:grid-cols-[19rem_minmax(0,1fr)]">
      <PlatformPlanBuilder
        v-model:kind="kind"
        v-model:action="action"
        v-model:target="target"
        v-model:keyword="keyword"
        :resources="resources"
        :selection="selection"
        :show-target="showTarget"
        :hits="hits"
        :more="!!more"
        :searched="searched"
        :revision="revision"
        :busy="!!busy"
        :busy-search="busy === 'search'"
        @search="search()"
        @next="search(true)"
        @scaffold="scaffold"
        @save-schema="save(platformDocumentSchema(resources), 'schema')"
        @save-linked="save(linkedPlanExample, 'beispiel')"
        @save-assignment="save(publishAssignmentExample, 'auftrag')"
      />
      <div class="grid min-w-0 gap-4">
        <Card class="min-w-0 p-4 sm:p-5">
          <JsonEditor
            :model-value="source"
            label="Plattformplan"
            hint="JSON bis 512 KiB · maximal 25 Schritte. Beim Bearbeiten verfällt die bisherige Vorschau."
            :disabled="!!busy"
            :busy="busy === 'preview'"
            @update:model-value="changeSource"
            @select="selectFile"
            @check="preview"
            @save="saveSource"
          />
        </Card>
        <TransferDiagnostic v-if="issue" :issue="issue" :request="review?.id" />
        <PlatformReceipt
          v-if="review"
          :result="receipt ?? review.result"
          :request="review.id"
          :disabled="!!busy"
          @save="save"
          @edit="load"
        >
          <PlatformConfirmControls
            v-model:confirmation="confirmation"
            :writable="writable"
            :deleting="deleting"
            :can-confirm="review.result.results[0]?.values?.can_confirm === true"
            :confirmable="confirmable"
            :busy="!!busy"
            :applying="busy === 'apply'"
            :deletion="deletion"
            @apply="apply"
            @resume="run('apply', resume)"
          />
        </PlatformReceipt>
      </div>
    </div>
  </div>
</template>
