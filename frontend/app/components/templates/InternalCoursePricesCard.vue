<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef } from 'vue'
import { CalendarRange, FileJson, Plus, Trash2 } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Input from '~/components/ui/Input.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { CourseCursor } from '~/lib/course-library'
import {
  loadInternalCourses,
  matchInternalCourses,
  parsePeriodsInput,
  parsePeriodsJson,
  saveInternalCoursePrices,
  type InternalCourseItem,
  type PricePeriod,
} from '~/lib/internal-course-prices'

const emit = defineEmits<{ saved: [count: number] }>()

const client = usePortal()
const { session } = usePortalAuth()

const open = ref(false)
const activeTab = ref<'periods' | 'json'>('periods')
const loading = ref(false)
const loadingMore = ref(false)
const saving = ref(false)
const loaded = ref(false)
const loadError = ref('')
const saveError = ref('')
const saveNotice = ref('')
const courses = shallowRef<InternalCourseItem[]>([])
const nextCursor = shallowRef<CourseCursor | null>(null)
const hasMore = ref(false)
const rows = shallowRef<PricePeriod[]>([{ id: crypto.randomUUID(), from: '', to: '', amount: '' }])
const jsonText = ref('')
let controller: AbortController | undefined

const tabItems: readonly TabItem[] = [
  { value: 'periods', label: 'Zeiträume' },
  { value: 'json', label: 'JSON-Import' },
]

const openCount = computed(() => courses.value.filter((item) => item.existingAmount === null).length)
const periodResult = computed(() => parsePeriodsInput(rows.value))
const periodPreview = computed(() =>
  periodResult.value.error ? null : matchInternalCourses(courses.value, periodResult.value.periods),
)
const jsonResult = computed(() => (jsonText.value.trim() ? parsePeriodsJson(jsonText.value) : null))
const jsonPreview = computed(() =>
  jsonResult.value && !jsonResult.value.error
    ? matchInternalCourses(courses.value, jsonResult.value.periods)
    : null,
)
const moneyFmt = new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR' })

onScopeDispose(() => {
  controller?.abort()
})

async function fetchCourses(append = false) {
  if (!client || !session.value) return
  if (append && (!hasMore.value || !nextCursor.value || loadingMore.value || loading.value)) return
  if (!append) {
    controller?.abort()
    nextCursor.value = null
    hasMore.value = false
  }
  const activeController = new AbortController()
  controller = activeController
  const { signal } = activeController
  if (append) loadingMore.value = true
  else loading.value = true
  loadError.value = ''
  try {
    const page = await loadInternalCourses(
      client,
      session.value,
      signal,
      false,
      append ? (nextCursor.value ?? undefined) : undefined,
    )
    if (signal.aborted) return
    if (append) {
      const seen = new Set(courses.value.map((item) => item.jobId))
      courses.value = [...courses.value, ...page.items.filter((item) => !seen.has(item.jobId))]
    } else {
      courses.value = page.items
    }
    nextCursor.value = page.nextCursor
    hasMore.value = page.hasMore
    loaded.value = true
  } catch {
    if (!signal.aborted) loadError.value = 'Interne Durchführungen konnten nicht geladen werden.'
  } finally {
    if (!signal.aborted) {
      loading.value = false
      loadingMore.value = false
    }
  }
}

function handleToggle(isOpen: boolean) {
  open.value = isOpen
  if (isOpen && !loaded.value && !loading.value) {
    void fetchCourses()
  }
}

function addPeriod() {
  rows.value = [...rows.value, { id: crypto.randomUUID(), from: '', to: '', amount: '' }]
}

function updateRow(id: string, patch: Partial<Omit<PricePeriod, 'id'>>) {
  rows.value = rows.value.map((row) => (row.id === id ? { ...row, ...patch } : row))
}

function removeRow(id: string) {
  if (rows.value.length <= 1) {
    rows.value = [{ id: crypto.randomUUID(), from: '', to: '', amount: '' }]
    return
  }
  rows.value = rows.value.filter((row) => row.id !== id)
}

function insertExample() {
  saveError.value = ''
  jsonText.value = JSON.stringify(
    [
      { from: '2026-01-01', to: '2026-06-30', amount: 1800 },
      { from: '2026-07-01', to: '2026-12-31', amount: 1950 },
    ],
    null,
    2,
  )
}

async function importFile(file: File) {
  saveError.value = ''
  if (file.size > 256 * 1024) {
    saveError.value = 'Die JSON-Datei darf höchstens 256 KB groß sein.'
    return
  }
  jsonText.value = await file.text()
}

async function applyPreview(source: 'periods' | 'json') {
  if (!client || !session.value || saving.value) return
  saveError.value = ''
  saveNotice.value = ''
  const preview = source === 'periods' ? periodPreview.value : jsonPreview.value
  if (!preview || !preview.changes.length) return
  controller?.abort()
  controller = new AbortController()
  const { signal } = controller
  saving.value = true
  try {
    await saveInternalCoursePrices(client, session.value, preview.changes, signal)
    if (signal.aborted) return
    saveNotice.value = `${preview.changes.length} Kundenpreise gespeichert. Bestehende abweichende Preise blieben geschützt.`
    emit('saved', preview.changes.length)
    await fetchCourses()
  } catch {
    if (!signal.aborted) {
      saveError.value = 'Preise konnten nicht gespeichert werden. Bitte Eingaben prüfen und erneut versuchen.'
    }
  } finally {
    if (!signal.aborted) saving.value = false
  }
}
</script>

<template>
  <Disclosure
    :open="open"
    label="Kundenpreise nach Zeitraum & JSON-Import"
    content-class="grid gap-4 p-4"
    @toggle="handleToggle"
  >
    <template #icon>
      <CalendarRange class="size-4 text-primary" aria-hidden="true" />
    </template>
    <template #summary>
      <span class="flex flex-wrap items-center gap-2">
        <span class="font-semibold">Kundenpreise nach Zeitraum &amp; JSON-Import</span>
        <Badge v-if="loaded" :variant="openCount ? 'warning' : 'success'">
          {{ courses.length }} intern · {{ openCount }} ohne Preis
        </Badge>
      </span>
    </template>

    <template v-if="open">
      <p class="text-xs text-muted-foreground">
        Der erste Kurstermin bestimmt den Zeitraum. Bereits eingetragene abweichende Preise bleiben geschützt.
      </p>

      <AsyncState v-if="loading && !loaded" state="loading" />
      <div v-else-if="loadError" class="grid gap-2">
        <Alert tone="destructive">{{ loadError }}</Alert>
        <Button variant="outline" size="sm" class="justify-self-start" @click="fetchCourses()">
          Erneut laden
        </Button>
      </div>
      <template v-else>
        <Alert v-if="saveNotice" tone="success">{{ saveNotice }}</Alert>
        <Alert v-if="saveError" tone="destructive">{{ saveError }}</Alert>

        <Tabs v-model="activeTab" :items="tabItems" label="Kundenpreise erfassen" class="grid gap-4">
          <template #periods>
            <div class="grid gap-3">
              <div
                v-for="(row, index) in rows"
                :key="row.id"
                class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/40 p-3 sm:grid-cols-[1fr_1fr_1fr_auto] sm:items-end"
              >
                <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                  Von (Zeitraum {{ index + 1 }})
                  <Input
                    type="date"
                    :model-value="row.from"
                    :disabled="saving"
                    @update:model-value="updateRow(row.id, { from: String($event ?? '') })"
                  />
                </label>
                <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                  Bis
                  <Input
                    type="date"
                    :model-value="row.to"
                    :disabled="saving"
                    @update:model-value="updateRow(row.id, { to: String($event ?? '') })"
                  />
                </label>
                <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                  Kundenpreis (EUR)
                  <Input
                    type="text"
                    inputmode="decimal"
                    placeholder="z. B. 1800,00"
                    :model-value="row.amount"
                    :disabled="saving"
                    @update:model-value="updateRow(row.id, { amount: String($event ?? '') })"
                  />
                </label>
                <Button
                  type="button"
                  size="icon"
                  variant="ghost"
                  aria-label="Zeitraum entfernen"
                  :disabled="saving"
                  @click="removeRow(row.id)"
                >
                  <Trash2 class="size-4" aria-hidden="true" />
                </Button>
              </div>

              <Alert v-if="periodResult.error" tone="destructive">{{ periodResult.error }}</Alert>
              <p
                v-else-if="periodResult.periods.length && periodPreview"
                class="text-xs text-muted-foreground"
              >
                {{ periodPreview.changes.length }} Kurse zugeordnet ·
                {{ periodPreview.protectedCount }} bestehende Preise geschützt
                <template v-if="periodPreview.unmatchedCount">
                  · {{ periodPreview.unmatchedCount }} außerhalb der Zeiträume
                </template>
              </p>

              <div class="flex flex-wrap gap-2">
                <Button type="button" variant="outline" size="sm" :disabled="saving" @click="addPeriod">
                  <Plus class="size-4" aria-hidden="true" />
                  Zeitraum hinzufügen
                </Button>
                <Button
                  type="button"
                  size="sm"
                  :disabled="saving || !periodPreview?.changes.length"
                  @click="applyPreview('periods')"
                >
                  {{ saving ? 'Wird gespeichert …' : 'Preise übernehmen' }}
                </Button>
              </div>
            </div>
          </template>

          <template #json>
            <div class="grid gap-3">
              <div class="flex flex-wrap items-center gap-2">
                <Button type="button" variant="outline" size="sm" :disabled="saving" @click="insertExample">
                  <FileJson class="size-4" aria-hidden="true" />
                  Beispiel einfügen
                </Button>
                <FilePicker
                  label="JSON-Datei wählen"
                  accept=".json,application/json"
                  :disabled="saving"
                  @select="importFile"
                />
              </div>

              <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                Zeiträume als JSON (Felder: from/von, to/bis, amount/kundenpreis)
                <Textarea
                  v-model="jsonText"
                  rows="6"
                  placeholder='[{"from":"2026-01-01","to":"2026-06-30","amount":1800}]'
                  class="font-mono text-xs"
                  :disabled="saving"
                />
              </label>

              <Alert v-if="jsonResult?.error" tone="destructive">{{ jsonResult.error }}</Alert>
              <template v-else-if="jsonPreview">
                <p class="text-xs text-muted-foreground">
                  {{ jsonPreview.changes.length }} Kurse zugeordnet ·
                  {{ jsonPreview.protectedCount }} bestehende Preise geschützt
                </p>
                <ul
                  v-if="jsonPreview.matchedCourses.length"
                  class="grid max-h-48 gap-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
                >
                  <li
                    v-for="entry in jsonPreview.matchedCourses"
                    :key="entry.item.jobId"
                    class="flex flex-wrap items-center justify-between gap-2"
                  >
                    <span class="min-w-0 truncate">{{ entry.item.title }}</span>
                    <span class="font-medium tabular-nums">{{ moneyFmt.format(entry.amount) }}</span>
                  </li>
                </ul>
              </template>

              <Button
                type="button"
                size="sm"
                class="justify-self-start"
                :disabled="saving || !jsonPreview?.changes.length"
                @click="applyPreview('json')"
              >
                {{ saving ? 'Wird gespeichert …' : 'JSON übernehmen &amp; speichern' }}
              </Button>
            </div>
          </template>
        </Tabs>
        <p v-if="loadingMore" role="status" class="text-xs text-muted-foreground">
          Weitere Durchführungen werden geladen …
        </p>
        <InfiniteSentinel
          v-if="hasMore && !loading && !loadingMore && !loadError"
          @visible="fetchCourses(true)"
        />
      </template>
    </template>
  </Disclosure>
</template>
