<script setup lang="ts">
import { ref, shallowRef, onMounted, onUnmounted } from 'vue'
import { DateTime } from 'luxon'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { auditPage, auditExport, initialFilter, auditRange, type AuditPage } from '~/lib/admin-audit'
import type { DocumentCursor } from '~/lib/profile'
import { saveBlob } from '~/lib/document-download'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext }>()
const draft = ref(initialFilter(props.ctx.zone))
const applied = shallowRef({ ...draft.value })
const stack = shallowRef<DocumentCursor[]>([])
const data = shallowRef<AuditPage>()
const error = ref<'unavailable' | 'denied'>()
const warning = ref('')
const busy = ref(false)
async function load(cursors: DocumentCursor[] = stack.value, change = false) {
  if (busy.value) return
  const filter = change ? { ...draft.value } : applied.value
  warning.value = ''
  try {
    auditRange(filter)
  } catch {
    warning.value = 'Bitte wähle einen gültigen Zeitraum bis 93 Tage.'
    return
  }
  busy.value = true
  error.value = undefined
  data.value = undefined
  try {
    const result = await auditPage(props.ctx, auditRange(filter), cursors.at(-1))
    if (props.ctx.signal.aborted) return
    data.value = result
    applied.value = filter
    stack.value = cursors
  } catch (cause) {
    if (!props.ctx.signal.aborted) error.value = adminFailure(cause)
  } finally {
    busy.value = false
  }
}
function refresh() {
  if (!busy.value) void load()
}
onMounted(() => {
  refresh()
  window.addEventListener('focus', refresh)
})
onUnmounted(() => window.removeEventListener('focus', refresh))
async function download() {
  if (busy.value || !data.value) return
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
    <h2 class="font-display text-2xl font-semibold tracking-tight">Aktivitätsprotokoll</h2>
    <form class="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-4" @submit.prevent="load([], true)">
      <label>Von<Input v-model="draft.from" type="date" required /></label>
      <label>Bis<Input v-model="draft.to" type="date" required /></label>
      <label
        >Aktion<Select v-model="draft.action"
          ><option value="">Alle Aktionen</option>
          <option v-for="name in data?.actions" :key="name" :value="name">{{ name }}</option></Select
        ></label
      >
      <label
        >Suche<SearchField
          v-model="draft.search"
          label="Protokoll durchsuchen"
          maxlength="160"
          placeholder="Person oder Vorgang"
      /></label>
      <Button type="submit" shape="pill" :disabled="busy">Filter anwenden</Button>
      <Button variant="outline" shape="pill" :disabled="busy || !data?.items.length" @click="download"
        >Gefiltertes JSON laden</Button
      >
    </form>
    <p class="text-sm text-muted-foreground wrap-anywhere">
      {{ applied.from }} – {{ applied.to }} · {{ applied.zone }} · {{ applied.action || 'Alle Aktionen' }}
      {{ applied.search }} · Seite {{ stack.length + 1 }}
    </p>
    <p v-if="warning" role="alert" class="text-danger">{{ warning }}</p>
    <AsyncState v-if="error" :state="error" @retry="refresh" />
    <AsyncState v-else-if="!data" state="loading" />
    <AsyncState
      v-else-if="!data.items.length"
      state="empty"
      message="Keine sichtbaren Einträge für diesen Filter."
    />
    <Card v-else accent="lilac" class="min-w-0 overflow-hidden rounded-2xl p-0"
      ><ol class="divide-y">
        <li v-for="item in data.items" :key="item.id" class="grid gap-1 p-4 text-sm wrap-anywhere">
          <strong>{{ item.action }}</strong>
          <span
            >{{ item.actor_name || '–' }} ·
            {{
              DateTime.fromISO(item.created_at).setZone(applied.zone).toFormat('dd.MM.yyyy HH:mm:ss')
            }}</span
          >
          <span v-if="item.resource_id" class="text-muted-foreground"
            >{{ item.resource_kind }} {{ item.resource_id }}</span
          >
          <span v-if="item.changed_fields?.length">{{ item.changed_fields.filter(Boolean).join(', ') }}</span>
          <span v-if="item.payment">{{ item.payment.amount }} {{ item.payment.currency }}</span>
        </li>
      </ol></Card
    >
    <div v-if="data" class="flex flex-wrap gap-2">
      <Button variant="outline" :disabled="!stack.length || busy" @click="load(stack.slice(0, -1))"
        >Zurück</Button
      >
      <Button variant="outline" :disabled="busy" @click="refresh">Aktualisieren</Button>
      <Button
        variant="outline"
        :disabled="busy || !data.next_cursor"
        @click="data.next_cursor && load([...stack, data.next_cursor])"
        >Weiter</Button
      >
    </div>
  </section>
</template>
