<script setup lang="ts">
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { FileJson, ArrowLeft, Download } from 'lucide-vue-next'
import type { AdminContext } from '~/lib/admin'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import {
  actionLabels,
  sectionLabels,
  availableResources,
  findTargets,
  executePlan,
  parsePlan,
  planFile,
  planError,
  confirmedPlan,
  type Reviewed,
  type Target,
} from '~/lib/platform-transfer'
import { assertCurrent } from '~/lib/portal-setup'
import { saveJson } from '~/lib/exchange-export'
import { templateAccess, templateReceipt, resumeTemplate, type TemplateReceipt } from '~/lib/template-removal'
import { useInstallation } from '~/composables/useInstallation'
import {
  platformDocumentSchema,
  type PlatformPlan,
  type PlatformAction,
  type PlatformPlanResult,
} from '../../../shared/platform/contracts'
import { resourcePlan, linkedPlanExample, publishAssignmentExample } from '../../../shared/platform/resources'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import JsonEditor from '~/components/molecules/JsonEditor.vue'
import RecordPicker from '~/components/molecules/RecordPicker.vue'
import PlatformReceipt from '~/components/organisms/PlatformReceipt.vue'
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
  () => review.value?.document.operations.some((op) => op.action !== 'read') && !receipt.value,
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
      <Card class="grid min-w-0 gap-4 p-4">
        <div class="grid gap-2">
          <h3 class="font-semibold">Kursdateien</h3>
          <p class="text-sm text-muted-foreground">
            Für Kurse und Aufträge mit Anhängen oder mehrere JSON-Dateien aus einem ZIP.
          </p>
          <Button variant="outline" as-child
            ><NuxtLink to="/courses/exchange"
              ><FileJson aria-hidden="true" />Kursdaten übertragen</NuxtLink
            ></Button
          >
        </div>
        <div class="grid gap-3 border-t border-hairline pt-4">
          <h3 class="font-semibold">Plattformplan erstellen</h3>
          <label class="grid min-w-0 gap-1 text-sm"
            >Bereich<Select v-model="kind" class="min-w-0 truncate" :disabled="!!busy">
              <optgroup v-for="(label, group) in sectionLabels" :key="group" :label="label">
                <option
                  v-for="entry in resources.filter((entry) => entry.section === group)"
                  :key="entry.kind"
                  :value="entry.kind"
                >
                  {{ entry.label[0] }}
                </option>
              </optgroup></Select
            ></label
          >
          <label class="grid min-w-0 gap-1 text-sm"
            >Aktion<Select v-model="action" :disabled="!!busy">
              <option v-for="choice in selection.actions" :key="choice" :value="choice">
                {{ actionLabels[choice] }}
              </option>
            </Select></label
          >
          <template v-if="showTarget">
            <RecordPicker
              v-if="selection.targetKind"
              v-model="target"
              v-model:keyword="keyword"
              label="Datensatz"
              :items="hits"
              :more="!!more"
              :searched="searched"
              :busy="busy === 'search'"
              :disabled="!!busy"
              @search="search()"
              @next="search(true)"
            />
            <label class="grid min-w-0 gap-1 text-sm"
              >Datensatz-ID<Input v-model="target" :disabled="!!busy" class="font-mono" placeholder="UUID"
            /></label>
          </template>
          <p v-if="['update', 'archive'].includes(action) && !revision" class="text-xs text-muted-foreground">
            Lies den Datensatz zuerst, um seine aktuelle Version zu erhalten.
          </p>
          <Button :disabled="!!busy" variant="secondary" @click="scaffold">{{
            showTarget && !target ? 'Beispiel einsetzen' : 'Plan in den Editor laden'
          }}</Button>
        </div>
        <div class="grid gap-2 border-t border-hairline pt-3">
          <Button
            size="sm"
            variant="outline"
            :disabled="!!busy"
            @click="save(platformDocumentSchema(resources), 'schema')"
            ><Download aria-hidden="true" />JSON-Schema</Button
          >
          <Button size="sm" variant="ghost" :disabled="!!busy" @click="save(linkedPlanExample, 'beispiel')"
            >Beispiel mit Verknüpfungen</Button
          >
          <Button
            size="sm"
            variant="ghost"
            :disabled="!!busy"
            @click="save(publishAssignmentExample, 'auftrag')"
            >Beispiel für einen Auftrag</Button
          >
        </div>
      </Card>
      <div class="grid min-w-0 gap-4">
        <Card class="min-w-0 p-4 sm:p-5"
          ><JsonEditor
            :model-value="source"
            label="Plattformplan"
            hint="JSON bis 512 KiB · maximal 25 Schritte. Beim Bearbeiten verfällt die bisherige Vorschau."
            :disabled="!!busy"
            :busy="busy === 'preview'"
            @update:model-value="changeSource"
            @select="selectFile"
            @check="preview"
            @save="saveSource"
        /></Card>
        <TransferDiagnostic v-if="issue" :issue="issue" :request="review?.id" />
        <PlatformReceipt
          v-if="review"
          :result="receipt ?? review.result"
          :request="review.id"
          :disabled="!!busy"
          @save="save"
          @edit="load"
        >
          <div v-if="writable" class="grid gap-3 border-t border-hairline pt-4">
            <label v-if="deleting" class="grid gap-2 text-sm text-danger"
              >Vorlage endgültig löschen. Prüfe die Abhängigkeiten und gib DELETE ein.
              <Input
                v-model="confirmation"
                :disabled="!!busy || review.result.results[0]?.values?.can_confirm !== true"
                autocomplete="off"
            /></label>
            <Button
              :variant="deleting ? 'destructive' : 'default'"
              :disabled="!!busy || !confirmable"
              @click="apply"
              >{{
                busy === 'apply'
                  ? 'Wird gespeichert …'
                  : deleting
                    ? 'Vorlage endgültig löschen'
                    : 'Geprüfte Änderungen speichern'
              }}</Button
            >
          </div>
          <div v-if="deletion" class="grid gap-2" role="status">
            <p>
              {{
                deletion.status === 'completed'
                  ? 'Vorlage entfernt.'
                  : 'Die Löschung wurde noch nicht vollständig bestätigt.'
              }}
            </p>
            <Button
              v-if="deletion.status !== 'completed'"
              :disabled="!!busy"
              variant="outline"
              @click="run('apply', resume)"
              >Löschstatus prüfen</Button
            >
          </div>
        </PlatformReceipt>
      </div>
    </div>
  </div>
</template>
