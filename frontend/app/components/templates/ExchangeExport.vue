<script setup lang="ts">
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { useRoute } from '#app'
import SearchField from '~/components/atoms/SearchField.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import { downloadCsv } from '~/lib/csv-export'
import {
  exportChoices,
  portableExport,
  saveJson,
  type SourceKind,
  type ExportCursor,
} from '~/lib/exchange-export'
import { exchangeError, type ExchangeDiagnostic } from '~/lib/exchange-errors'
import type { ExchangeContext } from '~/lib/course-exchange'
import { fetchPortalQuery } from '~/lib/query-client'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { courseJsonExample } from '../../../shared/courses/course-json-package'
import { assertCurrent } from '~/lib/portal-setup'
import { abortSignalAny } from '~/lib/abort-signal'

async function saveSchema() {
  const { courseJsonPortableSchema } = await import('../../../shared/courses/course-json-schema')
  saveJson(courseJsonPortableSchema(), 'luminovia-kurs-schema.json')
}
const props = defineProps<{ context: ExchangeContext; offers: boolean }>()
const route = useRoute()
const kind = ref<SourceKind>(
  route.query.job && props.offers ? 'job' : route.query.template ? 'template' : 'run',
)
const target = ref('')
const search = ref('')
const selections = shallowRef<{ id: string; label: string }[]>([])
const checkedIds = shallowRef<string[]>([])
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
    signal: abortSignalAny([request.signal, props.context.signal]),
  }
}
onScopeDispose(() => request?.abort())
async function refresh(next = false, force = false) {
  const current = context()
  issue.value = undefined
  if (!next) {
    selections.value = []
    checkedIds.value = []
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
    const cursor = next ? more.value : undefined
    const cursorKey =
      cursor === undefined
        ? 'start'
        : typeof cursor === 'string'
          ? cursor
          : `${cursor.created_at}:${cursor.id}`
    const { options, next: nextCursor } = await fetchPortalQuery(
      {
        userId: current.session.user.id,
        key: `exchange:choices:${kind.value}:${cursorKey}`,
        ttlMs: 20_000,
        force,
        signal: current.signal,
      },
      (signal) => exportChoices({ ...current, signal }, kind.value, cursor),
    )
    if (current.signal.aborted) return
    const rows = selections.value.concat(options)
    if (new Set(rows.map((row) => row.id)).size !== rows.length) throw new Error('duplicate_source')
    selections.value = rows
    more.value = nextCursor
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
const checkedRows = computed(() => {
  const idSet = new Set(checkedIds.value)
  return filtered.value.filter((row) => idSet.has(row.id))
})
function toggleChecked(id: string, checked: boolean) {
  checkedIds.value = checked
    ? checkedIds.value.includes(id)
      ? checkedIds.value
      : [...checkedIds.value, id]
    : checkedIds.value.filter((item) => item !== id)
}
function selectAllFiltered() {
  checkedIds.value = filtered.value.map((row) => row.id)
}
function clearChecked() {
  checkedIds.value = []
}
function exportSourceCsv() {
  const list = checkedRows.value.length ? checkedRows.value : filtered.value
  if (!list.length) return
  const kindLabel = kind.value === 'template' ? 'Vorlage' : kind.value === 'job' ? 'Auftrag' : 'Durchführung'
  downloadCsv(
    `luminovia-export-quellen-${kind.value}.csv`,
    ['Typ', 'Titel', 'ID'],
    list.map((row) => [kindLabel, row.label, row.id]),
  )
}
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
async function downloadBatch() {
  const targets = checkedRows.value
  if (loading.value || saving.value || !targets.length) return
  const current = context()
  issue.value = undefined
  done.value = ''
  saving.value = true
  try {
    if (targets.length === 1 && targets[0]) {
      const { output, filename } = await portableExport(current, {
        kind: kind.value,
        id: targets[0].id,
        materials: materials.value,
        budget: budget.value,
        assignee: assignee.value,
      })
      await assertCurrent(current.client, current.session)
      current.signal.throwIfAborted()
      saveJson(output, filename)
      done.value = filename
      return
    }
    const items: unknown[] = []
    for (const row of targets) {
      current.signal.throwIfAborted()
      const { output } = await portableExport(current, {
        kind: kind.value,
        id: row.id,
        materials: materials.value,
        budget: budget.value,
        assignee: assignee.value,
      })
      items.push(output)
    }
    await assertCurrent(current.client, current.session)
    current.signal.throwIfAborted()
    const filename = `luminovia-export-${kind.value}-auswahl.json`
    saveJson(
      {
        format: 'luminovia-course-bundle-v1',
        kind: kind.value,
        exported_at: new Date().toISOString(),
        items,
      },
      filename,
    )
    done.value = `${items.length} Einträge (${filename})`
  } catch (error) {
    if (!current.signal.aborted) issue.value = exchangeError(error, 'export')
  } finally {
    if (!current.signal.aborted) saving.value = false
  }
}
const kindItems = computed<PortalSelectItem[]>(() => [
  selectItem('Durchführung', 'run'),
  selectItem('Vorlage', 'template'),
  ...(props.offers ? [selectItem('Auftrag', 'job')] : []),
])
const targetItems = computed<PortalSelectItem[]>(() => [
  selectItem(loading.value ? 'Lädt …' : !filtered.value.length ? 'Keine Einträge' : 'Eintrag wählen', ''),
  ...filtered.value.map((row) => selectItem(row.label, row.id)),
])
function setKind(value: unknown) {
  if (value === 'run' || value === 'template' || (value === 'job' && props.offers)) kind.value = value
}
function onSelectTarget(value: unknown) {
  target.value = fromSelectValue(value)
  done.value = ''
}
</script>
<template>
  <UCard
    :class="[portalCardClass({ accent: 'lilac' }), 'min-w-0 rounded-2xl']"
    :ui="{ body: 'grid min-w-0 content-start gap-4' }"
  >
    <h2 class="font-display flex items-center gap-2 text-lg font-semibold">
      <UIcon name="i-lucide-file-json" class="size-5 text-tone" aria-hidden="true" />JSON exportieren
    </h2>
    <label class="grid gap-1 text-sm"
      >Quelle
      <USelect
        :model-value="kind"
        :items="kindItems"
        value-key="value"
        label-key="label"
        :disabled="saving"
        class="w-full"
        @update:model-value="setKind"
      />
    </label>
    <SearchField
      v-if="selections.length > 0"
      v-model="search"
      label="Quelle suchen"
      placeholder="Titel suchen"
    />
    <label class="grid min-w-0 gap-1 text-sm"
      >Eintrag
      <USelect
        :model-value="toSelectValue(target)"
        :items="targetItems"
        value-key="value"
        label-key="label"
        :disabled="saving || loading"
        class="w-full"
        @update:model-value="onSelectTarget"
      />
    </label>
    <div
      v-if="filtered.length"
      class="grid gap-2 rounded-xl border border-hairline/70 bg-surface-muted/25 p-2.5 text-xs"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="font-medium text-muted tabular-nums">
          {{ checkedRows.length }} / {{ filtered.length }} markiert
        </span>
        <div class="flex flex-wrap gap-1.5">
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="saving"
            @click="selectAllFiltered"
          >
            Alle
          </UButton>
          <UButton
            v-if="checkedRows.length"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="saving"
            @click="clearChecked"
          >
            Leeren
          </UButton>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="saving"
            @click="exportSourceCsv"
          >
            CSV
          </UButton>
        </div>
      </div>
      <ul class="max-h-40 divide-y divide-hairline/60 overflow-y-auto">
        <li v-for="row in filtered" :key="row.id" class="py-0.5">
          <UCheckbox
            class="min-h-8 text-xs"
            :model-value="checkedIds.includes(row.id)"
            :disabled="saving"
            @update:model-value="toggleChecked(row.id, $event === true)"
          >
            <template #label>
              <span class="wrap-anywhere">{{ row.label }}</span>
            </template>
          </UCheckbox>
        </li>
      </ul>
      <UButton
        v-if="checkedRows.length"
        size="sm"
        color="primary"
        variant="soft"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="loading || saving"
        @click="downloadBatch"
      >
        {{ saving ? 'Export wird geprüft …' : `Auswahl JSON (${checkedRows.length})` }}
      </UButton>
    </div>
    <UButton
      v-if="more && !issue"
      color="neutral"
      variant="outline"
      size="sm"
      class="rounded-full"
      :disabled="loading || saving"
      @click="refresh(true)"
    >
      {{ loading ? 'Lädt …' : 'Weitere Einträge laden' }}
    </UButton>
    <div class="grid gap-1 border-y border-hairline/80 py-2">
      <UCheckbox
        v-if="kind !== 'template'"
        v-model="materials"
        label="Freigegebene Anhänge"
        :disabled="saving"
      />
      <UCheckbox v-model="budget" label="Planungsbudget" :disabled="saving" />
      <UCheckbox v-if="kind === 'job'" v-model="assignee" label="Name der Lehrkraft" :disabled="saving" />
    </div>
    <TransferDiagnostic v-if="issue" :issue="issue" />
    <UButton
      v-if="issue && !selections.length"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="loading"
      @click="refresh(false, true)"
      >Neu laden</UButton
    >
    <UButton
      color="primary"
      variant="solid"
      icon="i-lucide-download"
      class="rounded-full"
      :disabled="!target || loading || saving"
      @click="download"
      >{{ saving ? 'Export wird geprüft …' : 'JSON herunterladen' }}</UButton
    >
    <p v-if="done" role="status" class="break-all text-sm text-success">Exportiert · {{ done }}</p>
    <div class="grid gap-1 border-t border-hairline/80 pt-2">
      <UButton color="primary" variant="link" class="rounded-full" @click="saveSchema()">JSON-Schema</UButton>
      <UButton
        color="primary"
        variant="link"
        class="rounded-full"
        @click="saveJson(courseJsonExample('course'), 'luminovia-kurs-beispiel.json')"
        >Beispieldatei</UButton
      >
    </div>
  </UCard>
</template>
