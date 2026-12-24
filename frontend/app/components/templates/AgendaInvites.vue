<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortalAuth } from '~/composables/usePortalAuth'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import {
  invitations,
  recipients,
  respond,
  invite,
  type Cursor,
  type Invitation,
  type Reply,
} from '~/lib/agenda-tools'
import type { GlobalEvent } from '../../../shared/calendar/publications-schema'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
const props = defineProps<{ event?: GlobalEvent; direct?: string }>()
const { permissions } = usePortalAuth()
const labels: Record<string, string> = {
  pending: 'Offen',
  accepted: 'Zugesagt',
  tentative: 'Vielleicht',
  declined: 'Abgesagt',
}
const answers: Record<Reply, string> = {
  accepted: 'Zusagen',
  tentative: 'Vielleicht',
  declined: 'Absagen',
}
const search = ref(''),
  filter = ref(''),
  localQuery = ref(''),
  rsvpFilter = ref<'all' | 'pending' | 'accepted' | 'tentative' | 'declined' | 'withdrawn'>('all')
type RsvpFilterValue = typeof rsvpFilter.value
const ownRsvpFilterItems: Array<{ label: string; value: RsvpFilterValue }> = [
  { label: 'Alle Antworten', value: 'all' },
  { label: 'Offen', value: 'pending' },
  { label: 'Zugesagt', value: 'accepted' },
  { label: 'Vielleicht', value: 'tentative' },
  { label: 'Abgesagt', value: 'declined' },
]
const manageRsvpFilterItems: Array<{ label: string; value: RsvpFilterValue }> = [
  ...ownRsvpFilterItems,
  { label: 'Zurückgezogen', value: 'withdrawn' },
]
const pages = shallowRef<Cursor[]>([])
const selectedIds = shallowRef<string[]>([])
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () =>
    JSON.stringify([props.event?.id, props.event?.version, search.value, pages.value.at(-1), props.direct]),
  async (ctx) =>
    props.event
      ? {
          kind: 'manage' as const,
          ...(await recipients({ ...ctx, permissions: permissions.value }, props.event, search.value)),
        }
      : { kind: 'own' as const, ...(await invitations(ctx, pages.value.at(-1), props.direct)) },
  { cacheKey: 'agenda:invites' },
)
watch(value, () => {
  selectedIds.value = []
})
function badgeColor(
  statusKey: string,
  withdrawn = false,
): 'neutral' | 'success' | 'error' | 'info' | 'warning' {
  if (withdrawn) return 'neutral'
  if (statusKey === 'accepted') return 'success'
  if (statusKey === 'declined') return 'error'
  if (statusKey === 'tentative') return 'info'
  return 'warning'
}
const rosterSummary = computed(() => {
  if (value.value?.kind !== 'manage')
    return { pending: 0, accepted: 0, tentative: 0, declined: 0, withdrawn: 0 }
  let pending = 0
  let accepted = 0
  let tentative = 0
  let declined = 0
  let withdrawn = 0
  for (const row of value.value.roster) {
    if (row.withdrawn) withdrawn++
    else if (row.response === 'accepted') accepted++
    else if (row.response === 'tentative') tentative++
    else if (row.response === 'declined') declined++
    else pending++
  }
  return { pending, accepted, tentative, declined, withdrawn }
})
const filteredRoster = computed(() => {
  if (value.value?.kind !== 'manage') return []
  const term = localQuery.value.trim().toLocaleLowerCase('de')
  return value.value.roster.filter((row) => {
    if (rsvpFilter.value === 'withdrawn' && !row.withdrawn) return false
    if (rsvpFilter.value !== 'all' && rsvpFilter.value !== 'withdrawn') {
      if (row.withdrawn || row.response !== rsvpFilter.value) return false
    }
    if (!term) return true
    return `${row.name} ${row.user_code}`.toLocaleLowerCase('de').includes(term)
  })
})
const filteredOwn = computed(() => {
  if (value.value?.kind !== 'own') return []
  const term = localQuery.value.trim().toLocaleLowerCase('de')
  return value.value.items.filter((row) => {
    if (rsvpFilter.value !== 'all' && row.response !== rsvpFilter.value) return false
    if (!term) return true
    return row.title.toLocaleLowerCase('de').includes(term)
  })
})
const selectedRoster = computed(() => {
  const idSet = new Set(selectedIds.value)
  return filteredRoster.value.filter((row) => idSet.has(row.user_code))
})
const selectedOwn = computed(() => {
  const idSet = new Set(selectedIds.value)
  return filteredOwn.value.filter((row) => idSet.has(row.event_id))
})
const selectedOwnFuture = computed(() =>
  selectedOwn.value.filter((row) => Date.parse(row.ends_at) > Date.now()),
)
const selectedRosterInvitable = computed(() => selectedRoster.value.filter((row) => row.withdrawn))
const selectedRosterWithdrawable = computed(() => selectedRoster.value.filter((row) => !row.withdrawn))

function toggleSelect(id: string, checked: boolean) {
  selectedIds.value = checked
    ? selectedIds.value.includes(id)
      ? selectedIds.value
      : [...selectedIds.value, id]
    : selectedIds.value.filter((item) => item !== id)
}
function selectAllVisible() {
  if (value.value?.kind === 'manage') {
    selectedIds.value = filteredRoster.value.map((row) => row.user_code)
  } else {
    selectedIds.value = filteredOwn.value.map((row) => row.event_id)
  }
}
function clearSelection() {
  selectedIds.value = []
}
function resetFilters() {
  localQuery.value = ''
  rsvpFilter.value = 'all'
}
function reply(row: Invitation, answer: Reply) {
  void save((ctx) => respond(ctx, row, answer), 'Antwort gespeichert.')
}
function update(row: { user_code: string; revision: number }, enabled: boolean) {
  const item = props.event
  if (item)
    void save(
      (ctx) => invite({ ...ctx, permissions: permissions.value }, item, row, enabled),
      enabled ? 'Einladung gespeichert.' : 'Einladung zurückgezogen.',
    )
}
async function bulkReply(answer: Reply) {
  const targets = selectedOwnFuture.value
  if (!targets.length || busy.value || warning.value) return
  let ok = 0
  let failed = 0
  await save(
    async (ctx) => {
      for (const row of targets) {
        if (ctx.signal.aborted) return
        try {
          await respond(ctx, row, answer)
          ok++
        } catch {
          failed++
        }
      }
      if (failed > 0) throw new Error(`${ok} gespeichert, ${failed} fehlgeschlagen.`)
    },
    `${ok || targets.length} Antwort(en) gespeichert.`,
  )
  if (!warning.value) selectedIds.value = []
}
async function bulkInvite(enabled: boolean) {
  const item = props.event
  const targets = enabled ? selectedRosterInvitable.value : selectedRosterWithdrawable.value
  if (!item || !targets.length || busy.value || warning.value) return
  let ok = 0
  let failed = 0
  await save(
    async (ctx) => {
      for (const row of targets) {
        if (ctx.signal.aborted) return
        try {
          await invite({ ...ctx, permissions: permissions.value }, item, row, enabled)
          ok++
        } catch {
          failed++
        }
      }
      if (failed > 0) throw new Error(`${ok} aktualisiert, ${failed} fehlgeschlagen.`)
    },
    enabled
      ? `${ok || targets.length} Einladung(en) erneuert.`
      : `${ok || targets.length} Einladung(en) zurückgezogen.`,
  )
  if (!warning.value) selectedIds.value = []
}
function exportCsv() {
  if (value.value?.kind === 'manage') {
    const list = selectedRoster.value.length ? selectedRoster.value : filteredRoster.value
    if (!list.length) return
    downloadCsv(
      'luminovia-einladungsliste.csv',
      ['Name', 'Benutzercode', 'Status'],
      list.map((row) => [
        row.name,
        row.user_code,
        row.withdrawn ? 'Zurückgezogen' : (labels[row.response] ?? row.response),
      ]),
    )
    return
  }
  const list = selectedOwn.value.length ? selectedOwn.value : filteredOwn.value
  if (!list.length) return
  downloadCsv(
    'luminovia-einladungen.csv',
    ['Titel', 'Beginn', 'Ende', 'Zeitzone', 'Antwort'],
    list.map((row) => [
      row.title,
      courseTime(row.starts_at, row.time_zone),
      courseTime(row.ends_at, row.time_zone),
      row.time_zone,
      labels[row.response] ?? row.response,
    ]),
  )
}
function escapeIcs(text: string): string {
  return text.replaceAll('\\', '\\\\').replaceAll(';', '\\;').replaceAll(',', '\\,').replace(/\r?\n/g, '\\n')
}
function toIcsStamp(iso: string): string {
  return new Date(iso)
    .toISOString()
    .replace(/[-:]/g, '')
    .replace(/\.\d{3}Z$/, 'Z')
}
function exportIcs() {
  if (value.value?.kind === 'manage' && props.event) {
    const row = props.event
    const lines = [
      'BEGIN:VCALENDAR',
      'VERSION:2.0',
      'PRODID:-//Luminovia//Portal Invites//DE',
      'BEGIN:VEVENT',
      `UID:${row.id}@luminovia`,
      `DTSTAMP:${toIcsStamp(new Date().toISOString())}`,
      `DTSTART:${toIcsStamp(row.starts_at)}`,
      `DTEND:${toIcsStamp(row.ends_at)}`,
      `SUMMARY:${escapeIcs(row.title)}`,
      'END:VEVENT',
      'END:VCALENDAR',
    ]
    saveBlob(
      new Blob([lines.join('\r\n')], { type: 'text/calendar;charset=utf-8' }),
      'luminovia-einladung.ics',
    )
    return
  }
  const list = selectedOwn.value.length ? selectedOwn.value : filteredOwn.value
  if (!list.length) return
  const lines = [
    'BEGIN:VCALENDAR',
    'VERSION:2.0',
    'PRODID:-//Luminovia//Portal Invites//DE',
    ...list.flatMap((row) => [
      'BEGIN:VEVENT',
      `UID:${row.event_id}@luminovia`,
      `DTSTAMP:${toIcsStamp(new Date().toISOString())}`,
      `DTSTART:${toIcsStamp(row.starts_at)}`,
      `DTEND:${toIcsStamp(row.ends_at)}`,
      `SUMMARY:${escapeIcs(row.title)}`,
      'END:VEVENT',
    ]),
    'END:VCALENDAR',
  ]
  saveBlob(
    new Blob([lines.join('\r\n')], { type: 'text/calendar;charset=utf-8' }),
    'luminovia-einladungen.ics',
  )
}
</script>
<template>
  <div class="grid gap-3 text-sm">
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-4">
      <template v-if="value.kind === 'manage'">
        <form class="grid gap-2" @submit.prevent="search = filter.trim()">
          <label class="grid gap-1"
            >Name oder Benutzercode<UInput v-model="filter" required minlength="2" maxlength="100" /></label
          ><UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="filter.trim().length < 2"
            >Person suchen</UButton
          >
        </form>
        <p v-if="search && !value.found.length">Keine weiteren Treffer.</p>
        <div v-for="row in value.found" :key="row.user_code" class="grid gap-2">
          <p>{{ row.name }} · {{ row.user_code }}</p>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="update(row, true)"
            >Einladen</UButton
          >
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2 border-t pt-3">
          <h3 class="font-semibold">Einladungsliste · {{ value.roster.length }}</h3>
          <div class="flex flex-wrap gap-1.5">
            <UBadge color="success" variant="subtle" class="tabular-nums"
              >Zugesagt: {{ rosterSummary.accepted }}</UBadge
            >
            <UBadge color="warning" variant="subtle" class="tabular-nums"
              >Offen: {{ rosterSummary.pending }}</UBadge
            >
            <UBadge v-if="rosterSummary.tentative" color="info" variant="subtle" class="tabular-nums">
              Vielleicht: {{ rosterSummary.tentative }}
            </UBadge>
            <UBadge v-if="rosterSummary.declined" color="error" variant="subtle" class="tabular-nums">
              Abgesagt: {{ rosterSummary.declined }}
            </UBadge>
            <UBadge v-if="rosterSummary.withdrawn" color="neutral" variant="subtle" class="tabular-nums">
              Zurückgezogen: {{ rosterSummary.withdrawn }}
            </UBadge>
          </div>
        </div>
        <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
          <SearchField
            v-model="localQuery"
            label="Einladungsliste filtern"
            placeholder="Name oder Benutzercode"
          />
          <USelect
            v-model="rsvpFilter"
            :items="manageRsvpFilterItems"
            value-key="value"
            label-key="label"
            aria-label="Antwort filtern"
          />
        </div>
        <div v-if="localQuery.trim() || rsvpFilter !== 'all'" class="flex flex-wrap items-center gap-1.5">
          <UButton
            v-if="localQuery.trim()"
            type="button"
            size="sm"
            color="neutral"
            variant="soft"
            trailing-icon="i-lucide-x"
            class="h-7 min-h-0 rounded-full px-2.5 text-xs"
            @click="localQuery = ''"
          >
            Suche: {{ localQuery.trim() }}
          </UButton>
          <UButton
            v-if="rsvpFilter !== 'all'"
            type="button"
            size="sm"
            color="neutral"
            variant="soft"
            trailing-icon="i-lucide-x"
            class="h-7 min-h-0 rounded-full px-2.5 text-xs"
            @click="rsvpFilter = 'all'"
          >
            Filter: {{ rsvpFilter === 'withdrawn' ? 'Zurückgezogen' : labels[rsvpFilter] }}
          </UButton>
          <UButton
            v-if="localQuery.trim() && rsvpFilter !== 'all'"
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            class="h-7 min-h-0 rounded-full px-2.5 text-xs"
            @click="resetFilters"
          >
            Zurücksetzen
          </UButton>
        </div>
        <div
          v-if="filteredRoster.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/70 bg-surface-muted/30 px-3 py-2 text-xs"
        >
          <span class="font-medium text-muted-foreground tabular-nums"
            >{{ selectedIds.length }} ausgewählt</span
          >
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="selectAllVisible"
            >Alle auswählen</UButton
          >
          <UButton
            v-if="selectedIds.length"
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            @click="clearSelection"
          >
            Auswahl aufheben
          </UButton>
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportCsv"
          >
            CSV
          </UButton>
          <UButton
            v-if="props.event"
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportIcs"
          >
            ICS
          </UButton>
          <UButton
            v-if="selectedRosterInvitable.length"
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="bulkInvite(true)"
          >
            Erneut einladen ({{ selectedRosterInvitable.length }})
          </UButton>
          <UButton
            v-if="selectedRosterWithdrawable.length"
            type="button"
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            @click="bulkInvite(false)"
          >
            Zurückziehen ({{ selectedRosterWithdrawable.length }})
          </UButton>
        </div>
        <div v-for="row in filteredRoster" :key="row.user_code" class="grid gap-2 border-t pt-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <UCheckbox
                class="min-h-6 shrink-0"
                :model-value="selectedIds.includes(row.user_code)"
                :aria-label="row.name + ' auswählen'"
                @update:model-value="toggleSelect(row.user_code, $event === true)"
              />
              <p class="font-medium">{{ row.name }}</p>
            </div>
            <UBadge :color="badgeColor(row.response, row.withdrawn)" variant="subtle">
              {{ row.withdrawn ? 'Zurückgezogen' : labels[row.response] }}
            </UBadge>
          </div>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="justify-self-start rounded-full"
            @click="update(row, row.withdrawn)"
            >{{ row.withdrawn ? 'Erneut einladen' : 'Einladung zurückziehen' }}</UButton
          >
        </div>
      </template>
      <template v-else>
        <div v-if="value.items.length" class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
          <SearchField v-model="localQuery" label="Einladungen durchsuchen" placeholder="Titel suchen …" />
          <USelect
            v-model="rsvpFilter"
            :items="ownRsvpFilterItems"
            value-key="value"
            label-key="label"
            aria-label="Antwort filtern"
          />
        </div>
        <div v-if="localQuery.trim() || rsvpFilter !== 'all'" class="flex flex-wrap items-center gap-1.5">
          <UButton
            v-if="localQuery.trim()"
            type="button"
            size="sm"
            color="neutral"
            variant="soft"
            trailing-icon="i-lucide-x"
            class="h-7 min-h-0 rounded-full px-2.5 text-xs"
            @click="localQuery = ''"
          >
            Suche: {{ localQuery.trim() }}
          </UButton>
          <UButton
            v-if="rsvpFilter !== 'all'"
            type="button"
            size="sm"
            color="neutral"
            variant="soft"
            trailing-icon="i-lucide-x"
            class="h-7 min-h-0 rounded-full px-2.5 text-xs"
            @click="rsvpFilter = 'all'"
          >
            Antwort: {{ labels[rsvpFilter] ?? rsvpFilter }}
          </UButton>
          <UButton
            v-if="localQuery.trim() && rsvpFilter !== 'all'"
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            class="h-7 min-h-0 rounded-full px-2.5 text-xs"
            @click="resetFilters"
          >
            Zurücksetzen
          </UButton>
        </div>
        <div
          v-if="filteredOwn.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/70 bg-surface-muted/30 px-3 py-2 text-xs"
        >
          <span class="font-medium text-muted-foreground tabular-nums"
            >{{ selectedIds.length }} ausgewählt</span
          >
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="selectAllVisible"
            >Alle auswählen</UButton
          >
          <UButton
            v-if="selectedIds.length"
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            @click="clearSelection"
          >
            Auswahl aufheben
          </UButton>
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportCsv"
          >
            CSV
          </UButton>
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportIcs"
          >
            ICS
          </UButton>
          <template v-if="selectedOwnFuture.length">
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              @click="bulkReply('accepted')"
            >
              Zusagen ({{ selectedOwnFuture.length }})
            </UButton>
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              @click="bulkReply('tentative')"
            >
              Vielleicht ({{ selectedOwnFuture.length }})
            </UButton>
            <UButton
              type="button"
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              @click="bulkReply('declined')"
            >
              Absagen ({{ selectedOwnFuture.length }})
            </UButton>
          </template>
        </div>
        <p v-if="!filteredOwn.length">Keine Einladungen.</p>
        <article v-for="row in filteredOwn" :key="row.event_id" class="grid gap-2 border-b pb-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <UCheckbox
                class="min-h-6 shrink-0"
                :model-value="selectedIds.includes(row.event_id)"
                :aria-label="row.title + ' auswählen'"
                @update:model-value="toggleSelect(row.event_id, $event === true)"
              />
              <h3 class="font-semibold">{{ row.title }}</h3>
            </div>
            <UBadge :color="badgeColor(row.response)" variant="subtle">{{ labels[row.response] }}</UBadge>
          </div>
          <p class="tabular-nums text-muted-foreground">
            {{ courseTime(row.starts_at, row.time_zone) }} – {{ courseTime(row.ends_at, row.time_zone) }} ·
            {{ row.time_zone }}
          </p>
          <div v-if="Date.parse(row.ends_at) > Date.now()" class="flex flex-wrap gap-2">
            <UButton
              v-for="(label, choice) in answers"
              :key="choice"
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="choice === row.response"
              @click="reply(row, choice)"
              >{{ label }}</UButton
            >
          </div>
        </article>
        <UButton
          v-if="pages.length"
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="pages = pages.slice(0, -1)"
          >Zurück</UButton
        >
        <UButton
          v-if="value.next_cursor"
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="pages = [...pages, value.next_cursor]"
          >Weiter</UButton
        >
      </template>
    </fieldset>
  </div>
</template>
