<script setup lang="ts">
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { useRoute } from '#app'
import { Download, FileJson } from 'lucide-vue-next'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import {
  exportChoices,
  portableExport,
  saveJson,
  type SourceKind,
  type ExportCursor,
} from '~/lib/exchange-export'
import { exchangeError, type ExchangeDiagnostic } from '~/lib/exchange-errors'
import type { ExchangeContext } from '~/lib/course-exchange'
import { courseJsonExample, courseJsonPortableSchema } from '../../../shared/courses/course-json-package'
import { assertCurrent } from '~/lib/portal-setup'
const props = defineProps<{ context: ExchangeContext; offers: boolean }>()
const route = useRoute()
const kind = ref<SourceKind>(
  route.query.job && props.offers ? 'job' : route.query.template ? 'template' : 'run',
)
const target = ref('')
const search = ref('')
const selections = shallowRef<{ id: string; label: string }[]>([])
const more = shallowRef<ExportCursor>()
const materials = ref(false)
const budget = ref(false)
const assignee = ref(false)
const issue = shallowRef<ExchangeDiagnostic>()
const loading = ref(false)
const saving = ref(false)
const done = ref('')
let request: AbortController | undefined
function context() {
  request?.abort()
  request = new AbortController()
  return {
    ...props.context,
    signal: AbortSignal.any([request.signal, props.context.signal]),
  }
}
onScopeDispose(() => request?.abort())
async function refresh(next = false) {
  const current = context()
  issue.value = undefined
  if (!next) {
    selections.value = []
    target.value = ''
    search.value = ''
    more.value = undefined
    materials.value = false
    budget.value = false
    assignee.value = false
    done.value = ''
  }
  loading.value = true
  try {
    const { options, next: cursor } = await exportChoices(current, kind.value, next ? more.value : undefined)
    if (current.signal.aborted) return
    const rows = selections.value.concat(options)
    if (new Set(rows.map((row) => row.id)).size !== rows.length) throw new Error('duplicate_source')
    selections.value = rows
    more.value = cursor
    const preset = route.query[kind.value]
    if (!target.value && typeof preset === 'string' && rows.some((r) => r.id === preset))
      target.value = preset
  } catch (error) {
    if (!current.signal.aborted) issue.value = exchangeError(error, 'export')
  } finally {
    if (!current.signal.aborted) loading.value = false
  }
}
watch(kind, () => void refresh(), { immediate: true })
const filtered = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return selections.value.filter(
    (row) => row.id === target.value || !term || row.label.toLocaleLowerCase('de').includes(term),
  )
})
async function download() {
  if (loading.value || saving.value || !selections.value.some((row) => row.id === target.value)) return
  const current = context()
  issue.value = undefined
  done.value = ''
  saving.value = true
  try {
    const { output, filename } = await portableExport(current, {
      kind: kind.value,
      id: target.value,
      materials: materials.value,
      budget: budget.value,
      assignee: assignee.value,
    })
    await assertCurrent(current.client, current.session)
    current.signal.throwIfAborted()
    saveJson(output, filename)
    done.value = filename
  } catch (error) {
    if (!current.signal.aborted) issue.value = exchangeError(error, 'export')
  } finally {
    if (!current.signal.aborted) saving.value = false
  }
}
</script>
<template>
  <Card accent="lilac" class="grid min-w-0 content-start gap-4 rounded-2xl">
    <h2 class="font-display flex items-center gap-2 text-lg font-semibold">
      <FileJson class="size-5 text-tone" aria-hidden="true" />JSON exportieren
    </h2>
    <label class="grid gap-1 text-sm"
      >Quelle
      <Select v-model="kind" :disabled="saving"
        ><option value="run">Durchführung</option>
        <option value="template">Vorlage</option>
        <option v-if="offers" value="job">Auftrag</option></Select
      >
    </label>
    <SearchField
      v-if="selections.length > 8"
      v-model="search"
      label="Quelle suchen"
      placeholder="Titel suchen"
    />
    <label class="grid min-w-0 gap-1 text-sm"
      >Eintrag
      <Select v-model="target" :disabled="saving || loading" @change="done = ''">
        <option value="">
          {{ loading ? 'Lädt …' : !filtered.length ? 'Keine Einträge' : 'Eintrag wählen' }}
        </option>
        <option v-for="row in filtered" :key="row.id" :value="row.id">
          {{ row.label }}
        </option>
      </Select>
    </label>
    <Button
      v-if="more && !issue"
      variant="outline"
      size="sm"
      shape="pill"
      :disabled="loading || saving"
      @click="refresh(true)"
    >
      {{ loading ? 'Lädt …' : 'Weitere Einträge laden' }}
    </Button>
    <div class="grid gap-1 border-y border-hairline/80 py-2">
      <Checkbox v-if="kind !== 'template'" v-model="materials" :disabled="saving"
        >Freigegebene Anhänge</Checkbox
      >
      <Checkbox v-model="budget" :disabled="saving">Planungsbudget</Checkbox>
      <Checkbox v-if="kind === 'job'" v-model="assignee" :disabled="saving">Name der Lehrkraft</Checkbox>
    </div>
    <TransferDiagnostic v-if="issue" :issue="issue" />
    <Button
      v-if="issue && !selections.length"
      variant="outline"
      shape="pill"
      :disabled="loading"
      @click="refresh()"
      >Neu laden</Button
    >
    <Button shape="pill" :disabled="!target || loading || saving" @click="download"
      ><Download aria-hidden="true" />{{ saving ? 'Export wird geprüft …' : 'JSON herunterladen' }}</Button
    >
    <p v-if="done" role="status" class="break-all text-sm text-success">Exportiert · {{ done }}</p>
    <div class="grid gap-1 border-t border-hairline/80 pt-2">
      <Button
        variant="link"
        shape="pill"
        @click="saveJson(courseJsonPortableSchema(), 'luminovia-kurs-schema.json')"
        >JSON-Schema</Button
      >
      <Button
        variant="link"
        shape="pill"
        @click="saveJson(courseJsonExample('course'), 'luminovia-kurs-beispiel.json')"
        >Beispieldatei</Button
      >
    </div>
  </Card>
</template>
