<script setup lang="ts">
import { computed, ref, shallowRef, onMounted, onUnmounted } from 'vue'
import { DateTime } from 'luxon'
import { RotateCcw, Trash2 } from 'lucide-vue-next'
import { adminFailure, type AdminContext } from '~/lib/admin'
import {
  auditPage,
  auditExport,
  clearAuditActivity,
  formatAuditAction,
  formatResourceKind,
  initialFilter,
  auditRange,
  type AuditPage,
} from '~/lib/admin-audit'
import type { DocumentCursor } from '~/lib/profile'
import { saveBlob } from '~/lib/document-download'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Card from '~/components/ui/Card.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext }>()
const defaults = initialFilter(props.ctx.zone)
const draft = ref({ ...defaults })
const applied = shallowRef({ ...defaults })
const stack = shallowRef<DocumentCursor[]>([])
const data = shallowRef<AuditPage>()
const knownActions = shallowRef<string[]>([])
const canClear = ref(false)
const error = ref<'unavailable' | 'denied'>()
const warning = ref('')
const notice = ref('')
const busy = ref(false)
const clearOpen = ref(false)
const clearConfirmed = ref(false)
const clearing = ref(false)
const clearError = ref('')

const activeFilterCount = computed(() => {
  let count = 0
  if (draft.value.from !== defaults.from) count++
  if (draft.value.to !== defaults.to) count++
  if (draft.value.action !== '') count++
  if (draft.value.search.trim() !== '') count++
  return count
})

const actionOptions = computed(() =>
  knownActions.value
    .map((name) => ({ value: name, ...formatAuditAction(name) }))
    .sort((a, b) => a.label.localeCompare(b.label, 'de')),
)

function mergeActions(incoming: string[]) {
  if (!incoming.length) return
  const merged = new Set([...knownActions.value, ...incoming])
  knownActions.value = [...merged].sort()
}

function resetFilters() {
  draft.value = { ...defaults }
  void load([], true)
}

async function load(cursors: DocumentCursor[] = stack.value, change = false, silent = false) {
  if (busy.value || clearing.value) return
  const filter = change ? { ...draft.value } : applied.value
  warning.value = ''
  if (!silent) notice.value = ''
  try {
    auditRange(filter)
  } catch {
    warning.value = 'Bitte wähle einen gültigen Zeitraum bis 93 Tage.'
    return
  }
  busy.value = true
  if (!silent) {
    error.value = undefined
  }
  try {
    const result = await auditPage(props.ctx, auditRange(filter), cursors.at(-1))
    if (props.ctx.signal.aborted) return
    data.value = result
    mergeActions(result.actions)
    canClear.value = result.can_clear
    applied.value = filter
    stack.value = cursors
  } catch (cause) {
    if (props.ctx.signal.aborted) return
    const kind = adminFailure(cause)
    if (kind === 'denied') {
      data.value = undefined
      knownActions.value = []
      canClear.value = false
      error.value = 'denied'
    } else if (!silent || !data.value) {
      error.value = kind
    }
  } finally {
    busy.value = false
  }
}
function refresh() {
  if (!busy.value && !clearing.value && document.visibilityState === 'visible') {
    void load(stack.value, false, true)
  }
}
function openClearDialog() {
  clearConfirmed.value = false
  clearError.value = ''
  clearOpen.value = true
}
async function confirmClear() {
  if (clearing.value || !canClear.value || !clearConfirmed.value) return
  clearing.value = true
  clearError.value = ''
  notice.value = ''
  warning.value = ''
  let shouldReload = false
  try {
    const result = await clearAuditActivity(props.ctx)
    if (props.ctx.signal.aborted) return
    clearOpen.value = false
    clearConfirmed.value = false
    notice.value =
      result.removed === 1
        ? '1 Eintrag im Verwaltungsprotokoll wurde bereinigt.'
        : `${result.removed} Einträge im Verwaltungsprotokoll wurden bereinigt.`
    stack.value = []
    shouldReload = true
  } catch (cause) {
    if (props.ctx.signal.aborted) return
    if (adminFailure(cause) === 'denied') {
      clearOpen.value = false
      data.value = undefined
      knownActions.value = []
      canClear.value = false
      error.value = 'denied'
    } else {
      clearError.value = 'Protokoll konnte nicht bereinigt werden. Bitte versuche es erneut.'
    }
  } finally {
    clearing.value = false
  }
  if (shouldReload && !props.ctx.signal.aborted) {
    await load([], false, true)
  }
}
onMounted(() => {
  void load()
  window.addEventListener('focus', refresh)
})
onUnmounted(() => window.removeEventListener('focus', refresh))
async function download() {
  if (busy.value || clearing.value || !data.value) return
  busy.value = true
  warning.value = ''
  try {
    const result = await auditExport(props.ctx, auditRange(applied.value))
    if (!props.ctx.signal.aborted)
      saveBlob(
        new Blob([JSON.stringify(result, null, 2)], { type: 'application/json' }),
        'Aktivitaeten-' + applied.value.from + '.json',
      )
  } catch (cause) {
    if (adminFailure(cause) === 'denied') {
      data.value = undefined
      knownActions.value = []
      canClear.value = false
      error.value = 'denied'
    } else
      warning.value =
        (cause as { code?: string })?.code === '54000'
          ? 'Mehr als 1.000 Einträge. Bitte schränke den Filter ein.'
          : 'Export konnte nicht geladen werden.'
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      title="Aktivitätsprotokoll"
      description="Ereignisse nach Zeitraum, Aktion oder Suchbegriff filtern und exportieren."
    >
      <template v-if="canClear" #actions>
        <Button
          variant="outline"
          shape="pill"
          class="border-danger/35 text-danger hover:bg-danger/10"
          :disabled="busy || clearing"
          @click="openClearDialog"
        >
          <Trash2 class="size-4" aria-hidden="true" />
          Protokoll bereinigen
        </Button>
      </template>
    </PageHeader>
    <Card accent="lilac" class="rounded-2xl p-4">
      <form class="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-4" @submit.prevent="load([], true)">
        <label class="grid gap-1 text-sm font-medium"
          >Von<Input v-model="draft.from" type="date" required
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Bis<Input v-model="draft.to" type="date" required
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Aktion<Select v-model="draft.action"
            ><option value="">Alle Aktionen</option>
            <option
              v-for="option in actionOptions"
              :key="option.value"
              :value="option.value"
              :title="option.value"
            >
              {{ option.label }}
            </option></Select
          ></label
        >
        <label class="grid gap-1 text-sm font-medium"
          >Suche<SearchField
            v-model="draft.search"
            label="Protokoll durchsuchen"
            maxlength="160"
            placeholder="Person oder Vorgang"
        /></label>
        <div class="flex flex-wrap items-center gap-2 sm:col-span-2 xl:col-span-4">
          <Button type="submit" shape="pill" :disabled="busy || clearing">Filter anwenden</Button>
          <Button
            v-if="activeFilterCount > 0"
            type="button"
            variant="ghost"
            shape="pill"
            :disabled="busy || clearing"
            @click="resetFilters"
          >
            <RotateCcw class="size-4" aria-hidden="true" />
            Filter zurücksetzen
          </Button>
          <Badge v-if="activeFilterCount > 0" variant="info" class="tabular-nums">
            {{ activeFilterCount }} Filter aktiv
          </Badge>
          <Button
            variant="outline"
            shape="pill"
            :disabled="busy || clearing || !data?.items.length"
            @click="download"
            >Gefiltertes JSON laden</Button
          >
        </div>
      </form>
    </Card>
    <p
      class="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-muted-foreground tabular-nums wrap-anywhere"
    >
      <span>
        {{ applied.from }} – {{ applied.to }} · {{ applied.zone }} ·
        {{ applied.action ? formatAuditAction(applied.action).label : 'Alle Aktionen' }}
        {{ applied.search ? `· „${applied.search}“` : '' }} · Seite {{ stack.length + 1 }}
      </span>
      <span v-if="busy && data" class="text-xs">Wird aktualisiert…</span>
    </p>
    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <Alert v-if="warning" tone="destructive">{{ warning }}</Alert>
    <AsyncState v-if="error && !data" :state="error" @retry="load(stack)" />
    <AsyncState v-else-if="!data" state="loading" />
    <template v-else>
      <Alert v-if="error" tone="destructive">
        Aktualisierung fehlgeschlagen. Es wird der zuletzt geladene Stand angezeigt.
      </Alert>
      <AsyncState
        v-if="!data.items.length"
        state="empty"
        message="Keine sichtbaren Einträge für diesen Filter."
      />
      <Card v-else accent="lilac" class="min-w-0 overflow-hidden rounded-2xl p-0"
        ><ol class="divide-y divide-hairline/80" :aria-busy="busy">
          <li v-for="item in data.items" :key="item.id" class="grid gap-1.5 p-4 text-sm wrap-anywhere">
            <div class="flex flex-wrap items-center gap-2">
              <strong>{{ formatAuditAction(item.action).label }}</strong>
              <Badge :variant="formatAuditAction(item.action).variant">
                {{ formatAuditAction(item.action).category }}
              </Badge>
              <code
                class="rounded bg-surface-muted px-1.5 py-0.5 font-mono text-xs text-muted-foreground"
                :title="item.action"
                >{{ item.action }}</code
              >
            </div>
            <span class="tabular-nums"
              >{{ item.actor_name || '–' }} ·
              {{
                DateTime.fromISO(item.created_at).setZone(applied.zone).toFormat('dd.MM.yyyy HH:mm:ss')
              }}</span
            >
            <span v-if="item.resource_id" class="flex flex-wrap items-center gap-1.5 text-muted-foreground">
              <span v-if="item.resource_kind">{{ formatResourceKind(item.resource_kind) }}</span>
              <code class="font-mono text-xs tabular-nums">{{ item.resource_id }}</code>
            </span>
            <span v-if="item.changed_fields?.length" class="text-xs text-muted-foreground">
              Geänderte Felder: {{ item.changed_fields.filter(Boolean).join(', ') }}
            </span>
            <span v-if="item.payment" class="font-medium tabular-nums"
              >{{ item.payment.amount }} {{ item.payment.currency }}</span
            >
          </li>
        </ol></Card
      >
    </template>
    <div v-if="data" class="flex flex-wrap gap-2">
      <Button
        variant="outline"
        shape="pill"
        :disabled="!stack.length || busy || clearing"
        @click="load(stack.slice(0, -1))"
        >Zurück</Button
      >
      <Button variant="tinted" shape="pill" :disabled="busy || clearing" @click="load(stack, false, false)"
        >Aktualisieren</Button
      >
      <Button
        variant="outline"
        shape="pill"
        :disabled="busy || clearing || !data.next_cursor"
        @click="data.next_cursor && load([...stack, data.next_cursor])"
        >Weiter</Button
      >
    </div>
    <Dialog
      :open="clearOpen"
      title="Protokoll bereinigen?"
      description="Entfernt die angezeigten Einträge aus der Verwaltungsaktivitätsansicht."
      @update:open="!clearing && (clearOpen = $event)"
    >
      <div class="grid gap-3">
        <Alert tone="warning">
          Diese Aktion leert die Einträge des Verwaltungsprotokolls. Das zugrunde liegende Audit-Protokoll
          bleibt vollständig erhalten.
        </Alert>
        <Alert v-if="clearError" tone="destructive">{{ clearError }}</Alert>
        <Checkbox v-model="clearConfirmed" :disabled="clearing">
          Ich bestätige, dass die Einträge im Verwaltungsprotokoll bereinigt werden sollen.
        </Checkbox>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="clearing" @click="clearOpen = false">
            Abbrechen
          </Button>
          <Button
            variant="destructive"
            shape="pill"
            :disabled="clearing || !clearConfirmed"
            @click="confirmClear"
          >
            {{ clearing ? 'Bereinigt…' : 'Jetzt bereinigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
  </section>
</template>
