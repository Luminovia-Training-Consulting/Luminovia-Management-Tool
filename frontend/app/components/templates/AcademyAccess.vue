<script setup lang="ts">
import { computed, onBeforeUnmount, onUnmounted, ref, shallowRef } from 'vue'
import { type AdminContext, adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { safeRandomUuid } from '~/lib/random-uuid'
import { portalCardClass } from '~/lib/tones'
import {
  supportAccess,
  type GrantList,
  type Grant,
  type SupportDetail,
  type AccessRequest,
} from '~/lib/academy-access'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx } = defineProps<{ ctx: AdminContext }>()
const list = shallowRef<GrantList>(),
  detail = shallowRef<SupportDetail>()
const busy = ref(false),
  error = ref<'unavailable' | 'denied'>(),
  message = ref(''),
  revoke = ref(''),
  confirmingBulkRevoke = ref(false)
const scope = ref<'course' | 'installation'>('course'),
  course = ref(''),
  purpose = ref(''),
  email = ref(''),
  duration = ref('60'),
  review = ref(false)
const grantSearch = ref('')
const statusFilter = ref<'all' | 'active' | 'expired' | 'revoked'>('all')
const selectedIds = shallowRef<string[]>([])
const copiedKey = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

const events = { read: 'Eingesehen', granted: 'Freigegeben', expired: 'Abgelaufen', revoked: 'Widerrufen' }
const statuses = { active: 'Aktiv', expired: 'Abgelaufen', revoked: 'Widerrufen' }
const scopeItems: PortalSelectItem[] = [
  selectItem('Ein Kurs', 'course'),
  selectItem('Gesamte Installation', 'installation'),
]
function onScopeChange(raw: unknown) {
  const next = fromSelectValue(raw)
  if (next === 'course' || next === 'installation') scope.value = next
}
const statusItems = computed<ToggleGroupChoice[]>(() => {
  const grants = list.value?.grants ?? []
  return [
    { value: 'all', label: `Alle (${grants.length})` },
    { value: 'active', label: `Aktiv (${grants.filter((g) => g.status === 'active').length})` },
    { value: 'expired', label: `Abgelaufen (${grants.filter((g) => g.status === 'expired').length})` },
    { value: 'revoked', label: `Widerrufen (${grants.filter((g) => g.status === 'revoked').length})` },
  ]
})
const filteredGrants = computed(() => {
  const term = grantSearch.value.trim().toLocaleLowerCase('de')
  return (list.value?.grants ?? []).filter((item) => {
    if (statusFilter.value !== 'all' && item.status !== statusFilter.value) return false
    if (!term) return true
    return [item.grantee_email, item.purpose, item.course_id ?? '', item.scope].some((val) =>
      val.toLocaleLowerCase('de').includes(term),
    )
  })
})
const activeFilteredGrants = computed(() => filteredGrants.value.filter((item) => item.status === 'active'))
const selectedActiveGrants = computed(() => {
  const idSet = new Set(selectedIds.value)
  return activeFilteredGrants.value.filter((item) => idSet.has(item.id))
})

function onStatusFilterChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'expired' || value === 'revoked') {
    statusFilter.value = value
    const allowed = new Set(activeFilteredGrants.value.map((item) => item.id))
    selectedIds.value = selectedIds.value.filter((id) => allowed.has(id))
  }
}

function toggleSelect(id: string, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
}

function selectAllActive() {
  selectedIds.value = activeFilteredGrants.value.map((item) => item.id)
}

function clearSelection() {
  selectedIds.value = []
  confirmingBulkRevoke.value = false
}

async function copyField(key: string, value: string) {
  if (!value) return
  try {
    await navigator.clipboard.writeText(value)
    copiedKey.value = key
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 2000)
  } catch {
    copiedKey.value = ''
  }
}

function exportGrantsCsv() {
  const targets = selectedIds.value.length
    ? filteredGrants.value.filter((item) => selectedIds.value.includes(item.id))
    : filteredGrants.value
  if (!targets.length) return
  downloadCsv(
    'luminovia-diagnosefreigaben.csv',
    ['ID', 'Supportkonto', 'Status', 'Bereich', 'Kurs-ID', 'Gültig bis', 'Zweck'],
    targets.map((item) => [
      item.id,
      item.grantee_email,
      statuses[item.status],
      item.scope === 'installation' ? 'Installation' : 'Kurs',
      item.course_id ?? '',
      new Date(item.expires_at).toLocaleString('de-DE'),
      item.purpose,
    ]),
  )
}

let retry: { key: string; id: string } | undefined
let timer: ReturnType<typeof setTimeout> | undefined
function resetDetail() {
  clearTimeout(timer)
  detail.value = undefined
}
onUnmounted(resetDetail)
async function load() {
  const keepStale = list.value !== undefined && !error.value
  busy.value = true
  error.value = undefined
  if (!keepStale) list.value = undefined
  revoke.value = ''
  selectedIds.value = []
  confirmingBulkRevoke.value = false
  resetDetail()
  try {
    const result = await supportAccess(ctx, { p_action: 'list' })
    if (result.action !== 'list') throw new Error('changed')
    list.value = result
  } catch (cause) {
    const kind = adminFailure(cause)
    if (kind === 'denied' || !keepStale) {
      list.value = undefined
      error.value = kind
    } else {
      message.value = 'Aktualisierung fehlgeschlagen. Bestehende Freigaben bleiben sichtbar.'
    }
  } finally {
    busy.value = false
  }
}
void load()
async function run(input: AccessRequest) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  resetDetail()
  message.value = ''
  revoke.value = ''
  try {
    const result = await supportAccess(ctx, input, list.value)
    if (result.action === 'grant' || result.action === 'revoke') {
      message.value = result.action === 'grant' ? 'Freigabe bestätigt.' : 'Freigabe widerrufen.'
      if (result.action === 'grant') {
        retry = undefined
        email.value = course.value = purpose.value = ''
        review.value = false
      }
      await load()
    } else if (result.action === 'audit' || result.action === 'read') {
      detail.value = result
      if (result.action === 'read')
        timer = setTimeout(resetDetail, Math.max(0, Date.parse(result.expires_at) - Date.now()))
    }
  } catch (cause) {
    message.value =
      adminFailure(cause) === 'denied'
        ? 'Keine Berechtigung für diese Aktion.'
        : 'Nicht bestätigt. Prüfe die Eingaben und lade den aktuellen Stand.'
  } finally {
    busy.value = false
  }
}
async function runBulkRevoke() {
  const snapshot = list.value
  const targets = [...selectedActiveGrants.value]
  if (!snapshot || !targets.length || busy.value || ctx.signal.aborted) return
  confirmingBulkRevoke.value = false
  busy.value = true
  resetDetail()
  message.value = ''
  let ok = 0
  let failedCount = 0
  try {
    for (const item of targets) {
      if (ctx.signal.aborted) return
      try {
        await supportAccess(ctx, { p_action: 'revoke', p_payload: { id: item.id } }, snapshot)
        ok++
      } catch {
        failedCount++
      }
    }
    if (ctx.signal.aborted) return
    await load()
    message.value = failedCount
      ? `${ok} Freigabe(n) widerrufen, ${failedCount} fehlgeschlagen.`
      : `${ok} Freigabe(n) widerrufen.`
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
function select(action: 'revoke' | 'read' | 'audit', item: Grant) {
  void run({ p_action: action, p_payload: { id: item.id } })
}
function grant() {
  if (!review.value) {
    review.value = true
    return
  }
  const fields = {
    scope: scope.value,
    course_id: scope.value === 'course' ? course.value.trim() : null,
    recipient_email: email.value.trim(),
    purpose: purpose.value.trim(),
    duration_minutes: Number(duration.value),
  }
  const key = JSON.stringify(fields)
  if (retry?.key !== key) retry = { key, id: safeRandomUuid() }
  void run({ p_action: 'grant', p_payload: { ...fields, id: retry.id } })
}
</script>
<template>
  <AsyncState v-if="!list" :state="error ?? 'loading'" @retry="load" />
  <template v-else>
    <UAlert v-if="message" color="info" variant="subtle" role="status" :description="message" />
    <UCard
      v-if="list.can_manage && list.can_issue && ctx.academy?.writable"
      :class="portalCardClass({ accent: 'mint' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-5' }"
    >
      <h2 class="font-display text-lg font-semibold tracking-tight">Diagnosezugriff freigeben</h2>
      <p>
        Wähle ein bestätigtes lokales Supportkonto ohne Akademie-Rolle. Der Zugriff ist zeitlich begrenzt.
      </p>
      <form class="grid gap-3" @submit.prevent="grant">
        <fieldset :disabled="busy || review" class="grid min-w-0 gap-3 md:grid-cols-2">
          <label class="grid gap-1"
            >E-Mail des Supportkontos<UInput
              :model-value="email"
              type="email"
              required
              maxlength="254"
              @update:model-value="email = String($event ?? '')"
          /></label>
          <label class="grid gap-1"
            >Bereich<USelect
              :model-value="scope"
              :items="scopeItems"
              value-key="value"
              label-key="label"
              @update:model-value="onScopeChange"
          /></label>
          <label v-if="scope === 'course'" class="grid gap-1"
            >Kurs-ID<UInput
              :model-value="course"
              required
              maxlength="36"
              minlength="36"
              @update:model-value="course = String($event ?? '')"
          /></label>
          <label class="grid gap-1"
            >Dauer in Minuten<UInput
              :model-value="duration"
              type="number"
              min="15"
              max="1440"
              step="1"
              required
              @update:model-value="duration = String($event ?? '')"
          /></label>
          <label class="grid gap-1 md:col-span-2"
            >Zweck der Freigabe<UInput
              :model-value="purpose"
              minlength="8"
              maxlength="240"
              required
              @update:model-value="purpose = String($event ?? '')"
          /></label>
        </fieldset>
        <div class="flex flex-wrap gap-2">
          <UButton type="submit" color="primary" class="rounded-full" :disabled="busy">{{
            review ? 'Diagnosezugriff bestätigen' : 'Freigabe prüfen'
          }}</UButton>
          <UButton
            v-if="review"
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="review = false"
            >Bearbeiten</UButton
          >
        </div>
      </form>
    </UCard>
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-display text-lg font-semibold tracking-tight">Freigaben</h2>
      <div class="flex flex-wrap items-center gap-2">
        <ExportButton v-if="filteredGrants.length" format="csv" :disabled="busy" @click="exportGrantsCsv">
          CSV exportieren
        </ExportButton>
        <UButton color="neutral" variant="outline" class="rounded-full" :disabled="busy" @click="load">
          Aktualisieren
        </UButton>
      </div>
    </div>
    <div v-if="list.grants.length" class="flex flex-wrap items-center gap-3">
      <SearchField
        v-model="grantSearch"
        class="w-full sm:min-w-56 sm:flex-1"
        label="Freigaben durchsuchen"
        placeholder="E-Mail, Zweck oder Kurs-ID"
      />
      <PortalToggleGroup
        :model-value="statusFilter"
        :items="statusItems"
        label="Freigabestatus filtern"
        :disabled="busy"
        @update:model-value="onStatusFilterChange"
      />
    </div>
    <div
      v-if="list.can_manage && activeFilteredGrants.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
    >
      <span class="font-medium tabular-nums">{{ selectedActiveGrants.length }} ausgewählt</span>
      <UButton
        v-if="selectedActiveGrants.length < activeFilteredGrants.length"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="selectAllActive"
      >
        Alle aktiven auswählen
      </UButton>
      <UButton
        v-if="selectedActiveGrants.length"
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        :disabled="busy"
        @click="clearSelection"
      >
        Auswahl aufheben
      </UButton>
      <UButton
        v-if="selectedActiveGrants.length && !confirmingBulkRevoke"
        size="sm"
        color="error"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="confirmingBulkRevoke = true"
      >
        Auswahl widerrufen ({{ selectedActiveGrants.length }})
      </UButton>
      <template v-if="confirmingBulkRevoke">
        <UButton
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="runBulkRevoke"
        >
          Widerruf bestätigen ({{ selectedActiveGrants.length }})
        </UButton>
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="confirmingBulkRevoke = false"
        >
          Abbrechen
        </UButton>
      </template>
    </div>
    <p v-if="!list.grants.length">Keine Freigaben vorhanden.</p>
    <p v-else-if="!filteredGrants.length" class="text-sm text-muted">
      Keine Freigaben für diesen Filter gefunden.
    </p>
    <UCard
      v-for="item in filteredGrants"
      :key="item.id"
      :class="portalCardClass({ accent: 'blue' })"
      :ui="{ body: 'grid min-w-0 gap-2 p-4 wrap-anywhere' }"
    >
      <div class="flex flex-wrap items-center gap-2">
        <UCheckbox
          v-if="list.can_manage && item.status === 'active'"
          :model-value="selectedIds.includes(item.id)"
          :disabled="busy"
          :aria-label="'Freigabe auswählen: ' + item.grantee_email"
          class="shrink-0"
          @update:model-value="toggleSelect(item.id, $event === true)"
        />
        <strong>{{ item.grantee_email }} · {{ statuses[item.status] }}</strong>
        <UButton
          type="button"
          size="sm"
          square
          color="neutral"
          variant="ghost"
          class="size-11 lg:size-9 min-h-11 lg:min-h-9 rounded-full"
          :icon="copiedKey === 'mail:' + item.id ? 'i-lucide-check' : 'i-lucide-copy'"
          aria-label="E-Mail kopieren"
          @click="copyField('mail:' + item.id, item.grantee_email)"
        />
      </div>
      <div class="flex flex-wrap items-center gap-1.5">
        <span>
          {{ item.scope === 'installation' ? 'Installation' : 'Kurs ' + item.course_id }} · bis
          {{ new Date(item.expires_at).toLocaleString('de-DE') }}
        </span>
        <UButton
          v-if="item.course_id"
          type="button"
          size="sm"
          square
          color="neutral"
          variant="ghost"
          class="size-11 lg:size-9 min-h-11 lg:min-h-9 rounded-full"
          :icon="copiedKey === 'course:' + item.id ? 'i-lucide-check' : 'i-lucide-copy'"
          aria-label="Kurs-ID kopieren"
          @click="copyField('course:' + item.id, item.course_id)"
        />
      </div>
      <p>{{ item.purpose }}</p>
      <div class="flex flex-wrap gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="select('audit', item)"
          >Protokoll anzeigen</UButton
        >
        <template v-if="item.status === 'active'">
          <UButton
            v-if="list.can_read && item.grantee_id === ctx.session.user.id"
            color="primary"
            class="rounded-full"
            :disabled="busy"
            @click="select('read', item)"
            >Diagnose lesen</UButton
          >
          <template v-if="list.can_manage">
            <UButton
              v-if="revoke !== item.id"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="revoke = item.id"
              >Widerrufen</UButton
            >
            <template v-else>
              <UButton
                color="error"
                variant="solid"
                class="rounded-full"
                :disabled="busy"
                @click="select('revoke', item)"
                >Widerruf bestätigen</UButton
              >
              <UButton
                color="neutral"
                variant="ghost"
                class="rounded-full"
                :disabled="busy"
                @click="revoke = ''"
                >Abbrechen</UButton
              >
            </template>
          </template>
        </template>
      </div>
      <template v-if="detail?.id === item.id">
        <ol v-if="detail.action === 'audit'" class="divide-y divide-hairline/80">
          <li v-for="(row, index) in detail.events" :key="index" class="py-2">
            {{ events[row.kind] }} · {{ new Date(row.at).toLocaleString('de-DE') }} {{ row.actor_id }}
          </li>
        </ol>
        <p v-else-if="detail.diagnostic.scope === 'course'">
          {{ detail.diagnostic.published ? 'Veröffentlicht' : 'Nicht veröffentlicht' }} ·
          {{ detail.diagnostic.session_count }} Termine
        </p>
        <p v-else>{{ detail.diagnostic.edition }} · Lizenz aktiv · Version {{ detail.diagnostic.release }}</p>
        <UButton
          class="justify-self-start rounded-full"
          color="neutral"
          variant="outline"
          @click="resetDetail"
          >Schließen</UButton
        >
      </template>
    </UCard>
  </template>
</template>
