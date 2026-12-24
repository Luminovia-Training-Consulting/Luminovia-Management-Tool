<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { applyArchive, archivePage } from '~/lib/course-archive'
import { courseTime, type CourseSummary } from '~/lib/course-library'
import { courseRpc } from '~/lib/course-request'
import { downloadCsv } from '~/lib/csv-export'

const props = defineProps<{ rows?: CourseSummary[] }>()
const emit = defineEmits<{ changed: [] }>()
const { roles } = useSessionRoles(() => false)
const isAdmin = computed(() => roles.value.includes('admin') || roles.value.includes('owner'))
const minCount = computed(() => (isAdmin.value ? 1 : 2))
const open = ref(false)
const source = ref('active')
const archived = computed(() => source.value === 'archive')
const offset = ref(0)
const search = ref('')
const publishedFilter = ref<'all' | 'published' | 'draft'>('all')
const companyFilter = ref('all')
const selected = shallowRef<string[]>([])
const lastSelectedId = ref('')
let nextShiftKey = false
const review = ref(false)
watch(
  [open, source],
  () => {
    offset.value = 0
    search.value = ''
    publishedFilter.value = 'all'
    companyFilter.value = 'all'
  },
  { flush: 'sync' },
)
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () =>
    open.value
      ? JSON.stringify([
          source.value,
          offset.value,
          props.rows?.map((r) => [r.id, r.published, r.archived_at, r.organisation_id]),
        ])
      : '',
  (ctx) => archivePage(ctx, archived.value, offset.value, props.rows),
  { cacheKey: 'course:archive' },
)
watch(
  value,
  () => {
    selected.value = []
    lastSelectedId.value = ''
    review.value = false
  },
  { flush: 'sync' },
)
const companyOptions = computed(() => {
  const names = new Set<string>()
  for (const row of value.value?.items ?? []) {
    if (row.organisation_name) names.add(row.organisation_name)
  }
  return [...names].sort((a, b) => a.localeCompare(b, 'de'))
})
const filteredItems = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return (value.value?.items ?? []).filter((row) => {
    if (publishedFilter.value === 'published' && !row.published) return false
    if (publishedFilter.value === 'draft' && row.published) return false
    if (companyFilter.value !== 'all' && row.organisation_name !== companyFilter.value) return false
    if (!term) return true
    return (
      row.title.toLocaleLowerCase('de').includes(term) ||
      row.organisation_name.toLocaleLowerCase('de').includes(term)
    )
  })
})
const activeFilters = computed(() => {
  const pills: Array<{ key: string; label: string; clear: () => void }> = []
  if (search.value.trim()) {
    pills.push({ key: 'search', label: `Suche: ${search.value.trim()}`, clear: () => (search.value = '') })
  }
  if (publishedFilter.value !== 'all') {
    pills.push({
      key: 'published',
      label: publishedFilter.value === 'published' ? 'Veröffentlicht' : 'Entwurf',
      clear: () => (publishedFilter.value = 'all'),
    })
  }
  if (companyFilter.value !== 'all') {
    pills.push({
      key: 'company',
      label: `Unternehmen: ${companyFilter.value}`,
      clear: () => (companyFilter.value = 'all'),
    })
  }
  return pills
})
function resetFilters() {
  search.value = ''
  publishedFilter.value = 'all'
  companyFilter.value = 'all'
}
const items = computed(() => (value.value?.items ?? []).filter((row) => selected.value.includes(row.id)))
function toggle(id: string, checked: boolean) {
  const useShift = nextShiftKey
  nextShiftKey = false
  if (useShift && lastSelectedId.value && lastSelectedId.value !== id) {
    const ordered = filteredItems.value.map((row) => row.id)
    const startIdx = ordered.indexOf(lastSelectedId.value)
    const endIdx = ordered.indexOf(id)
    if (startIdx >= 0 && endIdx >= 0) {
      const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
      const next = new Set(selected.value)
      for (let i = from; i <= to; i++) {
        const rangeId = ordered[i]
        if (!rangeId) continue
        if (checked) next.add(rangeId)
        else next.delete(rangeId)
      }
      selected.value = [...next]
      lastSelectedId.value = id
      return
    }
  }
  selected.value = checked
    ? selected.value.includes(id)
      ? selected.value
      : [...selected.value, id]
    : selected.value.filter((key) => key !== id)
  lastSelectedId.value = id
}
function selectAll() {
  selected.value = filteredItems.value.map((row) => row.id)
}
function clearSelection() {
  selected.value = []
  lastSelectedId.value = ''
}
function exportArchiveCsv() {
  const list = items.value.length ? items.value : filteredItems.value
  if (!list.length) return
  downloadCsv(
    items.value.length ? 'luminovia-kursarchiv-auswahl.csv' : 'luminovia-kursarchiv.csv',
    ['Titel', 'Unternehmen', 'Status', 'Archiviert', 'Start'],
    list.map((row) => [
      row.title,
      row.organisation_name,
      row.published ? 'Veröffentlicht' : 'Entwurf',
      row.archived_at ? 'Ja' : 'Nein',
      row.starts_at ? courseTime(row.starts_at, row.time_zone) : 'Ohne Termin',
    ]),
  )
}
async function confirm() {
  if (!review.value || busy.value || warning.value || items.value.length < minCount.value) return
  const useOverride = items.value.length === 1 && isAdmin.value
  await save(
    async (ctx) => {
      if (useOverride) {
        const receipt = z
          .int()
          .min(1)
          .max(50)
          .parse(
            await courseRpc(ctx, 'archive_course_runs', {
              p_archive: !archived.value,
              p_items: items.value.map(({ id, published, archived_at, organisation_id }) => ({
                id,
                published,
                archived_at,
                organisation_id,
              })),
              p_admin_override: true,
            }),
          )
        if (receipt !== items.value.length) throw new Error('archive_receipt')
      } else {
        await applyArchive(ctx, items.value, !archived.value)
      }
    },
    archived.value
      ? items.value.length === 1
        ? 'Kurs wiederhergestellt.'
        : 'Kurse wiederhergestellt.'
      : items.value.length === 1
        ? 'Kurs archiviert.'
        : 'Kurse archiviert.',
  )
  if (notice.value) {
    offset.value = 0
    emit('changed')
  }
}
const sourceItems = [
  { label: 'Aktuelle Kurse', value: 'active' },
  { label: 'Archivierte Kurse', value: 'archive' },
]
const publishedItems = [
  { label: 'Alle Status', value: 'all' },
  { label: 'Veröffentlicht', value: 'published' },
  { label: 'Entwurf', value: 'draft' },
]
const companyItems = computed(() => [
  { label: 'Alle Unternehmen', value: 'all' },
  ...companyOptions.value.map((company) => ({ label: company, value: company })),
])
function onSourceChange(value: unknown) {
  if (value === 'active' || value === 'archive') source.value = value
}
function onPublishedChange(value: unknown) {
  if (value === 'all' || value === 'published' || value === 'draft') publishedFilter.value = value
}
function onCompanyChange(value: unknown) {
  if (typeof value === 'string') companyFilter.value = value
}
</script>
<template>
  <UButton color="neutral" variant="outline" class="rounded-full" @click="open = true">Kursarchiv</UButton>
  <UModal
    v-model:open="open"
    title="Kursarchiv"
    :description="
      isAdmin
        ? 'Wähle mindestens eine Durchführung (Admin-Berechtigung). Der Veröffentlichungsstatus bleibt erhalten.'
        : 'Wähle mindestens zwei Durchführungen auf derselben Seite. Der Veröffentlichungsstatus bleibt erhalten.'
    "
    :ui="{
      content: 'max-h-[90dvh] w-[min(56rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto_auto]">
          <SearchField
            v-model="search"
            label="Kurse im Archiv durchsuchen"
            placeholder="Titel oder Unternehmen"
            :disabled="busy || review"
          />
          <USelect
            :model-value="source"
            :items="sourceItems"
            aria-label="Archivstatus"
            :disabled="busy || review"
            @update:model-value="onSourceChange"
          />
          <USelect
            :model-value="publishedFilter"
            :items="publishedItems"
            aria-label="Veröffentlichungsstatus"
            :disabled="busy || review"
            @update:model-value="onPublishedChange"
          />
        </div>
        <div v-if="companyOptions.length > 1" class="grid gap-2 sm:grid-cols-2">
          <USelect
            :model-value="companyFilter"
            :items="companyItems"
            aria-label="Unternehmen filtern"
            :disabled="busy || review"
            @update:model-value="onCompanyChange"
          />
        </div>
        <div v-if="activeFilters.length && !review" class="flex flex-wrap items-center gap-1.5">
          <UButton
            v-for="pill in activeFilters"
            :key="pill.key"
            size="sm"
            color="neutral"
            variant="soft"
            trailing-icon="i-lucide-x"
            class="min-h-7 gap-1 rounded-full px-2.5 text-xs"
            @click="pill.clear()"
          >
            {{ pill.label }}
          </UButton>
          <UButton
            v-if="activeFilters.length > 1"
            size="sm"
            color="neutral"
            variant="ghost"
            class="min-h-7 rounded-full px-2.5 text-xs"
            @click="resetFilters"
          >
            Filter zurücksetzen
          </UButton>
        </div>
        <p v-if="rows" class="text-xs text-muted-foreground">Aus den geladenen Kursen der Übersicht.</p>
        <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
        <AsyncState v-if="!value" :state="status" @retry="reload" />
        <template v-else>
          <UAlert
            v-if="!filteredItems.length"
            color="info"
            variant="subtle"
            role="status"
            description="Keine Durchführungen auf dieser Seite."
          />
          <div v-else-if="!review" class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-xs text-muted-foreground tabular-nums">{{ selected.length }} ausgewählt</span>
            <div class="flex flex-wrap gap-2">
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-download"
                class="rounded-full"
                :disabled="busy || !filteredItems.length"
                @click="exportArchiveCsv"
              >
                {{ items.length ? `Auswahl CSV (${items.length})` : 'CSV exportieren' }}
              </UButton>
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                :disabled="busy || !!warning || !filteredItems.length"
                @click="selectAll"
                >Alle auswählen</UButton
              >
              <UButton
                color="neutral"
                variant="ghost"
                size="sm"
                class="rounded-full"
                :disabled="busy || !selected.length"
                @click="clearSelection"
                >Auswahl leeren</UButton
              >
            </div>
          </div>
          <ul
            class="max-h-72 divide-y divide-hairline/80 overflow-y-auto rounded-xl border border-hairline/70 px-3"
          >
            <li
              v-for="row in review ? items : filteredItems"
              :key="row.id"
              class="flex flex-wrap items-center justify-between gap-2 py-2.5"
            >
              <span class="min-w-0 flex-1" @pointerdown="nextShiftKey = $event.shiftKey">
                <UCheckbox
                  :model-value="selected.includes(row.id)"
                  :disabled="busy || review || !!warning"
                  @update:model-value="toggle(row.id, $event === true)"
                >
                  <template #label>
                    <span class="font-medium wrap-anywhere">{{ row.title }}</span>
                    <span class="block text-xs text-muted-foreground tabular-nums">
                      {{ row.organisation_name }} ·
                      {{ row.starts_at ? courseTime(row.starts_at, row.time_zone) : 'Ohne Termin' }}
                    </span>
                  </template>
                </UCheckbox>
              </span>
              <UBadge
                :color="row.archived_at ? 'neutral' : row.published ? 'success' : 'neutral'"
                :variant="row.archived_at ? 'outline' : row.published ? 'subtle' : 'soft'"
              >
                {{ row.archived_at ? 'Archiviert' : row.published ? 'Veröffentlicht' : 'Entwurf' }}
              </UBadge>
            </li>
          </ul>
          <template v-if="review">
            <UAlert
              color="warning"
              variant="subtle"
              role="status"
              :description="
                archived
                  ? 'Veröffentlichte Kurse werden wieder sichtbar.'
                  : 'Offene oder besetzte Aufträge können die Archivierung verhindern.'
              "
            />
            <div class="flex flex-wrap gap-2">
              <UButton
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="busy"
                @click="review = false"
                >Auswahl ändern</UButton
              >
              <UButton class="rounded-full tabular-nums" :disabled="busy || !!warning" @click="confirm"
                >{{ items.length }} {{ items.length === 1 ? 'Kurs' : 'Kurse' }}
                {{ archived ? 'wiederherstellen' : 'archivieren' }}</UButton
              >
            </div>
          </template>
          <template v-else>
            <div class="flex justify-between gap-2">
              <UButton
                v-if="offset"
                color="neutral"
                variant="outline"
                class="rounded-full"
                @click="offset -= 50"
                >Vorherige Seite</UButton
              >
              <UButton
                v-if="value.has_more"
                color="neutral"
                variant="outline"
                class="rounded-full"
                @click="offset += 50"
                >Nächste Seite</UButton
              >
            </div>
            <UButton
              class="rounded-full tabular-nums"
              :disabled="items.length < minCount || !!warning"
              @click="review = true"
              >Auswahl prüfen ({{ items.length }})</UButton
            >
          </template>
        </template>
      </div>
    </template>
  </UModal>
</template>
