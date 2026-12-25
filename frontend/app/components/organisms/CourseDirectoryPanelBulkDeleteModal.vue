<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { DeletionPlan } from '~/lib/entity-removal'
import { getNumberFormatter } from '~/lib/format-cache'

export type BulkDeletePreviewItem = {
  id: string
  title: string
  plan: DeletionPlan | null
  status: 'pending' | 'deleted' | 'blocked' | 'denied' | 'failed'
  reason?: string
}

const props = defineProps<{
  open: boolean
  loading: boolean
  error: string
  items: readonly BulkDeletePreviewItem[]
  selectedCount: number
  confirmableCount: number
  canConfirm: boolean
  busy: boolean
  ack: boolean
  confirmText: string
}>()

const emit = defineEmits<{
  close: []
  confirm: []
  'update:ack': [value: boolean]
  'update:confirmText': [value: string]
}>()

const hasExecutionResults = () =>
  props.items.some(
    (item) => item.status === 'deleted' || item.status === 'failed' || item.status === 'denied',
  )

const countFormatter = getNumberFormatter('de-DE', { maximumFractionDigits: 0 })

const dependencyNames: Record<string, string> = {
  'public.course_runs': 'Kurse',
  'public.course_sessions': 'Termine',
  'private.course_sessions': 'Termine',
  'public.jobs': 'Aufträge',
  'public.job_sessions': 'Auftragstermine',
  'public.job_claims': 'Auftragszusagen',
  'public.assignment_sessions': 'Zuweisungstermine',
  'public.claim_events': 'Zuweisungsverlauf',
  'public.chat_rooms': 'Chaträume',
  'public.chat_members': 'Chatmitglieder',
  'public.messages': 'Nachrichten',
  'public.documents': 'Dokumente',
  'public.document_versions': 'Dokumentversionen',
  'public.invoices': 'Rechnungen',
  'public.invoice_items': 'Rechnungspositionen',
  'public.payment_records': 'Zahlungen',
  'public.course_enrolments': 'Einschreibungen',
  'public.notifications': 'Benachrichtigungen',
  'public.support_tickets': 'Supportanfragen',
  'public.website_enquiries': 'Webseitenanfragen',
  'private.course_resources': 'Kursmaterialien',
  'private.course_resource_acknowledgements': 'Materialbestätigungen',
  'private.course_attendance': 'Anwesenheitslisten',
  'private.course_teaching_outlines': 'Unterrichtsplanungen',
  'private.course_access_preparation': 'Zugangsvorbereitungen',
  'private.course_material_metadata_revisions': 'Materialversionen',
  'private.course_run_job_requests': 'Auftragsanfragen',
  'private.claim_revenue_ledger': 'Honorar- und Umsatzbuchungen',
  'private.company_lecturer_decisions': 'Dozentenentscheidungen',
  'private.job_dispatch': 'Dispositionsdaten',
  'private.course_weighted_policies': 'Bewertungsschemata',
  'private.wiki_revision_course_templates': 'Wiki-Verknüpfungen',
}

function humanizeDependency(table: string): string {
  const label = dependencyNames[table]
  if (label) return label
  const bare = table.includes('.') ? table.slice(table.indexOf('.') + 1) : table
  return bare.replace(/_/g, ' ')
}
</script>

<template>
  <UModal
    :open="open"
    title="Löschvorschau (Sammelauswahl)"
    description="Maximal 10 Durchführungen werden gleichzeitig geprüft. Nur ungebundene Einträge können gelöscht werden."
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[90dvh] w-[min(46rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto p-5',
    }"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <div class="grid min-w-0 gap-4 text-sm">
        <AsyncState v-if="loading" state="loading" variant="rows" :count="3" />
        <UAlert
          v-else-if="error && !items.length"
          color="error"
          variant="subtle"
          role="alert"
          :description="error"
        />
        <template v-else>
          <UAlert v-if="error" color="warning" variant="subtle" :description="error" />
          <UAlert
            v-if="selectedCount > 10"
            color="info"
            variant="subtle"
            :description="`Es werden nur die ersten 10 von ${selectedCount} ausgewählten Durchführungen geprüft.`"
          />
          <ul class="grid max-h-60 gap-2 overflow-y-auto">
            <li
              v-for="item in items"
              :key="item.id"
              class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/40 p-3"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="min-w-0 font-medium wrap-anywhere">{{ item.title }}</span>
                <UBadge
                  :color="
                    item.status === 'pending' ? 'warning' : item.status === 'deleted' ? 'success' : 'error'
                  "
                  variant="subtle"
                >
                  {{
                    item.status === 'pending'
                      ? 'Löschbar'
                      : item.status === 'deleted'
                        ? 'Gelöscht'
                        : item.status === 'blocked'
                          ? 'Blockiert'
                          : item.status === 'denied'
                            ? 'Kein Zugriff'
                            : 'Fehlgeschlagen'
                  }}
                </UBadge>
              </div>
              <p v-if="item.plan && Object.keys(item.plan.counts).length" class="text-xs text-muted">
                Betroffene Einträge:
                {{
                  Object.entries(item.plan.counts)
                    .map(([table, count]) => `${humanizeDependency(table)}: ${countFormatter.format(count)}`)
                    .join(' · ')
                }}
              </p>
              <p v-if="item.plan?.blockers.length" class="text-xs text-danger">
                Blocker:
                {{
                  item.plan.blockers
                    .map((b) => `${humanizeDependency(b.kind)} (${countFormatter.format(b.count)})`)
                    .join(', ')
                }}
              </p>
              <p v-if="item.reason" class="text-xs text-danger">
                {{ item.reason }}
              </p>
            </li>
          </ul>
          <div v-if="confirmableCount" class="grid gap-3">
            <UAlert
              color="error"
              variant="subtle"
              :description="`${confirmableCount} ${confirmableCount === 1 ? 'Durchführung wird' : 'Durchführungen werden'} unwiderruflich gelöscht.`"
            />
            <UCheckbox
              :model-value="ack"
              label="Ich verstehe, dass diese Löschung unwiderruflich ist."
              :disabled="busy"
              @update:model-value="emit('update:ack', $event === true)"
            />
            <label class="grid gap-1 text-xs text-muted">
              Zur Bestätigung DELETE eingeben
              <UInput
                :model-value="confirmText"
                placeholder="DELETE"
                autocomplete="off"
                autocapitalize="off"
                :spellcheck="false"
                :disabled="busy"
                class="w-full"
                @update:model-value="emit('update:confirmText', String($event ?? ''))"
              />
            </label>
          </div>
          <UAlert
            v-else-if="!hasExecutionResults()"
            color="info"
            variant="subtle"
            description="Keine der ausgewählten Durchführungen ist derzeit löschbar."
          />
        </template>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="emit('close')">Schließen</UButton>
        <UButton
          v-if="confirmableCount"
          color="error"
          variant="solid"
          :disabled="!canConfirm"
          @click="emit('confirm')"
        >
          {{ confirmableCount }} endgültig löschen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
