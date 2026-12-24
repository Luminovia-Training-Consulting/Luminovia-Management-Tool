<script setup lang="ts">
import { Download, X } from 'lucide-vue-next'
import { computed, ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortalAuth } from '~/composables/usePortalAuth'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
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
function badgeVariant(statusKey: string, withdrawn = false) {
  if (withdrawn) return 'neutral'
  if (statusKey === 'accepted') return 'success'
  if (statusKey === 'declined') return 'destructive'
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
          <label
            >Name oder Benutzercode<Input v-model="filter" required minlength="2" maxlength="100" /></label
          ><Button type="submit" :disabled="filter.trim().length < 2">Person suchen</Button>
        </form>
        <p v-if="search && !value.found.length">Keine weiteren Treffer.</p>
        <div v-for="row in value.found" :key="row.user_code" class="grid gap-2">
          <p>{{ row.name }} · {{ row.user_code }}</p>
          <Button variant="outline" @click="update(row, true)">Einladen</Button>
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2 border-t pt-3">
          <h3 class="font-semibold">Einladungsliste · {{ value.roster.length }}</h3>
          <div class="flex flex-wrap gap-1.5">
            <Badge variant="success" class="tabular-nums">Zugesagt: {{ rosterSummary.accepted }}</Badge>
            <Badge variant="warning" class="tabular-nums">Offen: {{ rosterSummary.pending }}</Badge>
            <Badge v-if="rosterSummary.tentative" variant="info" class="tabular-nums">
              Vielleicht: {{ rosterSummary.tentative }}
            </Badge>
            <Badge v-if="rosterSummary.declined" variant="destructive" class="tabular-nums">
              Abgesagt: {{ rosterSummary.declined }}
            </Badge>
            <Badge v-if="rosterSummary.withdrawn" variant="neutral" class="tabular-nums">
              Zurückgezogen: {{ rosterSummary.withdrawn }}
            </Badge>
          </div>
        </div>
        <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
          <SearchField
            v-model="localQuery"
            label="Einladungsliste filtern"
            placeholder="Name oder Benutzercode"
          />
          <Select v-model="rsvpFilter" aria-label="Antwort filtern">
            <option value="all">Alle Antworten</option>
            <option value="pending">Offen</option>
            <option value="accepted">Zugesagt</option>
            <option value="tentative">Vielleicht</option>
            <option value="declined">Abgesagt</option>
            <option value="withdrawn">Zurückgezogen</option>
          </Select>
        </div>
        <div v-if="localQuery.trim() || rsvpFilter !== 'all'" class="flex flex-wrap items-center gap-1.5">
          <Button
            v-if="localQuery.trim()"
            size="sm"
            variant="secondary"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="localQuery = ''"
          >
            Suche: {{ localQuery.trim() }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            v-if="rsvpFilter !== 'all'"
            size="sm"
            variant="secondary"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="rsvpFilter = 'all'"
          >
            Filter: {{ rsvpFilter === 'withdrawn' ? 'Zurückgezogen' : labels[rsvpFilter] }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            v-if="localQuery.trim() && rsvpFilter !== 'all'"
            size="sm"
            variant="ghost"
            shape="pill"
            class="h-7 px-2.5 text-xs"
            @click="resetFilters"
          >
            Zurücksetzen
          </Button>
        </div>
        <div
          v-if="filteredRoster.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/70 bg-surface-muted/30 px-3 py-2 text-xs"
        >
          <span class="font-medium text-muted-foreground tabular-nums"
            >{{ selectedIds.length }} ausgewählt</span
          >
          <Button size="sm" variant="outline" shape="pill" @click="selectAllVisible">Alle auswählen</Button>
          <Button v-if="selectedIds.length" size="sm" variant="ghost" shape="pill" @click="clearSelection">
            Auswahl aufheben
          </Button>
          <Button size="sm" variant="outline" shape="pill" @click="exportCsv">
            <Download class="size-3.5" aria-hidden="true" />
            CSV
          </Button>
          <Button v-if="props.event" size="sm" variant="outline" shape="pill" @click="exportIcs">
            <Download class="size-3.5" aria-hidden="true" />
            ICS
          </Button>
          <Button
            v-if="selectedRosterInvitable.length"
            size="sm"
            variant="outline"
            shape="pill"
            @click="bulkInvite(true)"
          >
            Erneut einladen ({{ selectedRosterInvitable.length }})
          </Button>
          <Button
            v-if="selectedRosterWithdrawable.length"
            size="sm"
            variant="destructive"
            shape="pill"
            @click="bulkInvite(false)"
          >
            Zurückziehen ({{ selectedRosterWithdrawable.length }})
          </Button>
        </div>
        <div v-for="row in filteredRoster" :key="row.user_code" class="grid gap-2 border-t pt-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <Checkbox
                class="min-h-6 shrink-0 gap-0"
                :model-value="selectedIds.includes(row.user_code)"
                :aria-label="row.name + ' auswählen'"
                @update:model-value="toggleSelect(row.user_code, Boolean($event))"
              />
              <p class="font-medium">{{ row.name }}</p>
            </div>
            <Badge :variant="badgeVariant(row.response, row.withdrawn)">
              {{ row.withdrawn ? 'Zurückgezogen' : labels[row.response] }}
            </Badge>
          </div>
          <Button variant="outline" class="justify-self-start" @click="update(row, row.withdrawn)">{{
            row.withdrawn ? 'Erneut einladen' : 'Einladung zurückziehen'
          }}</Button>
        </div>
      </template>
      <template v-else>
        <div v-if="value.items.length" class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
          <SearchField v-model="localQuery" label="Einladungen durchsuchen" placeholder="Titel suchen …" />
          <Select v-model="rsvpFilter" aria-label="Antwort filtern">
            <option value="all">Alle Antworten</option>
            <option value="pending">Offen</option>
            <option value="accepted">Zugesagt</option>
            <option value="tentative">Vielleicht</option>
            <option value="declined">Abgesagt</option>
          </Select>
        </div>
        <div v-if="localQuery.trim() || rsvpFilter !== 'all'" class="flex flex-wrap items-center gap-1.5">
          <Button
            v-if="localQuery.trim()"
            size="sm"
            variant="secondary"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="localQuery = ''"
          >
            Suche: {{ localQuery.trim() }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            v-if="rsvpFilter !== 'all'"
            size="sm"
            variant="secondary"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="rsvpFilter = 'all'"
          >
            Antwort: {{ labels[rsvpFilter] ?? rsvpFilter }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            v-if="localQuery.trim() && rsvpFilter !== 'all'"
            size="sm"
            variant="ghost"
            shape="pill"
            class="h-7 px-2.5 text-xs"
            @click="resetFilters"
          >
            Zurücksetzen
          </Button>
        </div>
        <div
          v-if="filteredOwn.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/70 bg-surface-muted/30 px-3 py-2 text-xs"
        >
          <span class="font-medium text-muted-foreground tabular-nums"
            >{{ selectedIds.length }} ausgewählt</span
          >
          <Button size="sm" variant="outline" shape="pill" @click="selectAllVisible">Alle auswählen</Button>
          <Button v-if="selectedIds.length" size="sm" variant="ghost" shape="pill" @click="clearSelection">
            Auswahl aufheben
          </Button>
          <Button size="sm" variant="outline" shape="pill" @click="exportCsv">
            <Download class="size-3.5" aria-hidden="true" />
            CSV
          </Button>
          <Button size="sm" variant="outline" shape="pill" @click="exportIcs">
            <Download class="size-3.5" aria-hidden="true" />
            ICS
          </Button>
          <template v-if="selectedOwnFuture.length">
            <Button size="sm" variant="outline" shape="pill" @click="bulkReply('accepted')">
              Zusagen ({{ selectedOwnFuture.length }})
            </Button>
            <Button size="sm" variant="outline" shape="pill" @click="bulkReply('tentative')">
              Vielleicht ({{ selectedOwnFuture.length }})
            </Button>
            <Button size="sm" variant="destructive" shape="pill" @click="bulkReply('declined')">
              Absagen ({{ selectedOwnFuture.length }})
            </Button>
          </template>
        </div>
        <p v-if="!filteredOwn.length">Keine Einladungen.</p>
        <article v-for="row in filteredOwn" :key="row.event_id" class="grid gap-2 border-b pb-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <Checkbox
                class="min-h-6 shrink-0 gap-0"
                :model-value="selectedIds.includes(row.event_id)"
                :aria-label="row.title + ' auswählen'"
                @update:model-value="toggleSelect(row.event_id, Boolean($event))"
              />
              <h3 class="font-semibold">{{ row.title }}</h3>
            </div>
            <Badge :variant="badgeVariant(row.response)">{{ labels[row.response] }}</Badge>
          </div>
          <p class="tabular-nums text-muted-foreground">
            {{ courseTime(row.starts_at, row.time_zone) }} – {{ courseTime(row.ends_at, row.time_zone) }} ·
            {{ row.time_zone }}
          </p>
          <div v-if="Date.parse(row.ends_at) > Date.now()" class="flex flex-wrap gap-2">
            <Button
              v-for="(label, choice) in answers"
              :key="choice"
              variant="outline"
              size="sm"
              :disabled="choice === row.response"
              @click="reply(row, choice)"
              >{{ label }}</Button
            >
          </div>
        </article>
        <Button v-if="pages.length" variant="outline" @click="pages = pages.slice(0, -1)">Zurück</Button>
        <Button v-if="value.next_cursor" variant="outline" @click="pages = [...pages, value.next_cursor]"
          >Weiter</Button
        >
      </template>
    </fieldset>
  </div>
</template>
