<script setup lang="ts">
import { Check, Copy, Download, FilePlus2, FileText, Wallet } from 'lucide-vue-next'
import { onBeforeUnmount, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { calendarFile } from '../../../shared/calendar/ical'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { saveBlob } from '~/lib/document-download'
import { money } from '~/lib/finance'
import { getDateTimeFormatter } from '~/lib/format-cache'
import type { Allocation, OrderFile } from '~/lib/orders'

const props = defineProps<{
  allocation: Allocation
  title?: string
  files: OrderFile[] | undefined
  fileError: boolean
  pending: string
  failed: string
}>()
defineEmits<{ download: [file: OrderFile]; retry: [] }>()
const date = getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short' })
const copied = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

function exportOrderIcs() {
  const zone = date.resolvedOptions().timeZone || 'UTC'
  const events = props.allocation.assignment_sessions
    .filter((slot) => Date.parse(slot.ends_at) > Date.parse(slot.starts_at))
    .map((slot) => ({
      id: slot.id,
      kind: 'assignment' as const,
      title: props.title || 'Bestätigter Auftrag',
      starts_at: slot.starts_at,
      ends_at: slot.ends_at,
      time_zone: zone,
    }))
  if (!events.length) return
  saveBlob(
    new Blob([calendarFile(events, props.title || 'Auftrag')], { type: 'text/calendar;charset=utf-8' }),
    'auftrag.ics',
  )
}

async function copyOrderSummary() {
  const lines = [
    props.title || 'Bestätigter Auftrag',
    props.allocation.currency && props.allocation.total_amount !== undefined
      ? `Gesamthonorar: ${money(props.allocation.total_amount, props.allocation.currency)}`
      : '',
    `Angenommen am: ${date.format(new Date(props.allocation.created_at))}`,
    ...props.allocation.assignment_sessions.map(
      (slot) => `- ${date.formatRange(new Date(slot.starts_at), new Date(slot.ends_at))}`,
    ),
  ].filter(Boolean)
  try {
    await navigator.clipboard.writeText(lines.join('\n'))
    copied.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => (copied.value = false), 2000)
  } catch {
    copied.value = false
  }
}
</script>

<template>
  <div class="space-y-2">
    <div v-if="allocation.currency && allocation.total_amount !== undefined">
      <p class="text-xs text-muted-foreground">Vereinbartes Gesamthonorar</p>
      <p class="text-lg font-semibold">{{ money(allocation.total_amount, allocation.currency) }}</p>
    </div>
    <Badge variant="success">Bestätigt</Badge>
    <p class="text-sm text-muted-foreground">
      Angenommen am {{ date.format(new Date(allocation.created_at)) }}
    </p>
    <div class="flex flex-wrap items-center gap-3">
      <Button as-child variant="outline" size="sm">
        <RouterLink :to="{ path: '/finance', query: { claim: allocation.id } }">
          <Wallet aria-hidden="true" />Honorar und Abrechnung
        </RouterLink>
      </Button>
      <Button
        v-if="allocation.total_amount !== undefined && allocation.total_amount > 0"
        as-child
        variant="outline"
        size="sm"
      >
        <RouterLink :to="{ path: '/finance', query: { invoice: 'new', claim: allocation.id } }">
          <FilePlus2 aria-hidden="true" />Rechnung einreichen
        </RouterLink>
      </Button>
      <Button variant="outline" size="sm" @click="copyOrderSummary">
        <Check v-if="copied" aria-hidden="true" />
        <Copy v-else aria-hidden="true" />
        {{ copied ? 'Kopiert' : 'Zusammenfassung kopieren' }}
      </Button>
      <Button
        v-if="allocation.assignment_sessions.length"
        variant="outline"
        size="sm"
        @click="exportOrderIcs"
      >
        <Download aria-hidden="true" />
        .ics exportieren
      </Button>
    </div>
  </div>
  <section class="space-y-2">
    <h3 class="font-semibold">Auftragstermine</h3>
    <p class="text-xs text-muted-foreground">Ortszeit · {{ date.resolvedOptions().timeZone }}</p>
    <ol class="border-s ps-4">
      <li
        v-for="slot in allocation.assignment_sessions"
        :key="slot.id"
        class="list-disc py-2 text-sm marker:text-primary"
      >
        {{ date.formatRange(new Date(slot.starts_at), new Date(slot.ends_at)) }}
      </li>
    </ol>
  </section>
  <section class="space-y-2">
    <h3 class="font-semibold">Auftragsdateien</h3>
    <AsyncState
      v-if="fileError"
      state="unavailable"
      message="Dateien konnten nicht geladen werden."
      @retry="$emit('retry')"
    />
    <AsyncState v-else-if="!files" state="loading" />
    <p v-else-if="!files.length" class="text-sm text-muted-foreground">Keine Dateien freigegeben.</p>
    <ul v-else class="divide-y">
      <li v-for="file in files" :key="file.id" class="py-2">
        <div class="flex items-center gap-2">
          <FileText aria-hidden="true" class="size-4 shrink-0 text-muted-foreground" />
          <div class="min-w-0 flex-1 text-sm wrap-anywhere">
            {{ file.original_name }}
            <p class="text-xs text-muted-foreground">
              {{ file.scope === 'job_after' ? 'Nach Auftragsannahme' : 'Vor Auftragsannahme' }}
            </p>
          </div>
          <Button
            v-if="file.status === 'clean' && file.current_version_id"
            size="icon"
            variant="outline"
            :disabled="!!pending"
            :aria-label="file.original_name + ' herunterladen'"
            @click="$emit('download', file)"
          >
            <Download aria-hidden="true" />
          </Button>
          <span v-else class="text-xs text-muted-foreground">Nicht verfügbar</span>
        </div>
        <Alert v-if="failed === file.id" tone="destructive" class="mt-2">
          Download fehlgeschlagen. <Button variant="link" @click="$emit('retry')">Auftrag neu laden</Button>
        </Alert>
      </li>
    </ul>
  </section>
  <Disclosure v-if="allocation.terms" trigger-class="text-sm font-medium">
    <template #summary>Bedingungen · Version {{ allocation.terms_version }}</template>
    <p class="mt-2 text-sm whitespace-pre-wrap wrap-anywhere">{{ allocation.terms }}</p>
  </Disclosure>
</template>
