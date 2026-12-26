<script setup lang="ts">
import { computed } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { CompanyWebhook, IntegrationKey } from '~/lib/company-integrations'
import { canReplayFailedDeliveries } from '~/lib/compliance-security'
import { formatDateTimeDe } from '~/lib/format-cache'

const props = defineProps<{
  totalHooks: number
  filteredHooks: readonly CompanyWebhook[]
  webhooksDenied: boolean
  hookFilter: 'all' | 'active' | 'inactive'
  hookFilterChoices: readonly ToggleGroupChoice[]
  hookSearch: string
  selectedHookIds: ReadonlySet<string>
  selectedHookCount: number
  activeFilteredCount: number
  allActiveSelected: boolean
  deliveryStatusFilter: 'all' | 'delivered' | 'failed' | 'pending'
  eligibleWebhookKeys: readonly IntegrationKey[]
  hookType: 'course' | 'course_premium' | 'accounting'
  hookKeyId: string
  hookDestination: string
  busy: boolean
  copiedSnippet: string
}>()

const emit = defineEmits<{
  'update:hookFilter': [value: unknown]
  'update:hookSearch': [value: string]
  selectAllActive: []
  clearSelection: []
  openBulkRevoke: []
  toggleSelect: [id: string, selected: boolean]
  copy: [kind: string, text: string]
  requestRevoke: [hook: CompanyWebhook]
  replayDlq: [hook: CompanyWebhook]
  'update:deliveryStatusFilter': [value: unknown]
  'update:hookType': [value: unknown]
  'update:hookKeyId': [value: string]
  'update:hookDestination': [value: string]
  submit: []
}>()

const deliveryFilterChoices: ToggleGroupChoice[] = [
  { value: 'all', label: 'Alle' },
  { value: 'delivered', label: 'Zugestellt' },
  { value: 'failed', label: 'Fehlgeschlagen' },
  { value: 'pending', label: 'Ausstehend' },
]

const hookTypeItems = [
  { label: 'Kursereignisse (Standard)', value: 'course' },
  { label: 'Kursereignisse (Premium)', value: 'course_premium' },
  { label: 'Buchhaltungsereignisse', value: 'accounting' },
]

const eligibleWebhookKeyItems = computed(() =>
  props.eligibleWebhookKeys.map((key) => ({ label: key.label, value: key.id })),
)

function failedDeliveriesCount(hook: CompanyWebhook): number {
  return hook.deliveries.filter((d) => d.state === 'failed').length
}

function filteredDeliveries(hook: CompanyWebhook) {
  const mode = props.deliveryStatusFilter
  if (mode === 'all') return hook.deliveries
  if (mode === 'delivered') {
    return hook.deliveries.filter((d) => d.state === 'delivered' || d.state === 'sent')
  }
  return hook.deliveries.filter((d) => d.state === mode)
}

function deliveryColor(state: string): 'success' | 'error' | 'neutral' | 'warning' {
  if (state === 'delivered' || state === 'sent') return 'success'
  if (state === 'failed') return 'error'
  if (state === 'cancelled') return 'neutral'
  return 'warning'
}

function deliveryLabel(state: string): string {
  if (state === 'delivered' || state === 'sent') return 'Zugestellt'
  if (state === 'failed') return 'Fehlgeschlagen'
  if (state === 'cancelled') return 'Abgebrochen'
  if (state === 'pending') return 'Ausstehend'
  return state
}
</script>

<template>
  <div class="grid gap-3 border-t border-hairline pt-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-webhook" class="size-4 text-muted" aria-hidden="true" />
        <h4 class="font-semibold">Signierte Webhooks</h4>
      </div>
      <PortalToggleGroup
        v-if="totalHooks > 0 && !webhooksDenied"
        :model-value="hookFilter"
        :items="hookFilterChoices"
        label="Webhooks filtern"
        @update:model-value="emit('update:hookFilter', $event)"
      />
    </div>
    <UAlert
      v-if="webhooksDenied"
      color="info"
      variant="subtle"
      role="status"
      description="Für dieses Konto sind keine Administratorrechte zum Verwalten von Webhooks vorhanden."
    />
    <template v-else>
      <SearchField
        v-if="totalHooks > 0"
        :model-value="hookSearch"
        label="Webhooks durchsuchen"
        placeholder="Zielalias, Schlüssel oder ID"
        :disabled="busy"
        @update:model-value="emit('update:hookSearch', $event)"
      />
      <div
        v-if="activeFilteredCount > 0"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      >
        <span class="font-medium tabular-nums">{{ selectedHookCount }} ausgewählt</span>
        <UButton
          v-if="!allActiveSelected"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('selectAllActive')"
        >
          Alle aktiven auswählen
        </UButton>
        <UButton
          v-if="selectedHookCount > 0"
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="emit('clearSelection')"
        >
          Auswahl aufheben
        </UButton>
        <UButton
          v-if="selectedHookCount > 0"
          size="sm"
          color="error"
          variant="solid"
          icon="i-lucide-trash-2"
          class="rounded-full"
          :disabled="busy"
          @click="emit('openBulkRevoke')"
        >
          Auswahl widerrufen ({{ selectedHookCount }})
        </UButton>
      </div>
      <AsyncState v-if="totalHooks === 0" state="empty" message="Keine Webhooks abonniert." />
      <AsyncState
        v-else-if="!filteredHooks.length"
        state="empty"
        message="Keine Webhooks für diesen Filter."
      />
      <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline">
        <li v-for="hook in filteredHooks" :key="hook.id" class="list-row-virtual grid gap-2 p-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex min-w-0 flex-wrap items-center gap-2">
              <UCheckbox
                v-if="hook.active"
                :model-value="selectedHookIds.has(hook.id)"
                :disabled="busy"
                :aria-label="'Webhook auswählen: ' + hook.destination"
                class="shrink-0"
                @update:model-value="emit('toggleSelect', hook.id, $event === true)"
              />
              <strong class="font-medium wrap-anywhere">{{ hook.destination }}</strong>
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                :icon="copiedSnippet === 'dest:' + hook.id ? 'i-lucide-check' : 'i-lucide-copy'"
                class="rounded-full"
                aria-label="Zielalias kopieren"
                @click="emit('copy', 'dest:' + hook.id, hook.destination)"
              />
              <UBadge
                :color="hook.active ? 'success' : 'neutral'"
                :variant="hook.active ? 'subtle' : 'outline'"
              >
                {{ hook.active ? 'Aktiv' : 'Inaktiv' }}
              </UBadge>
              <UBadge v-if="hook.accounting_events" color="neutral" variant="soft">Buchhaltung</UBadge>
              <UBadge
                v-else-if="hook.premium_events"
                color="neutral"
                variant="soft"
                class="bg-tone/15 text-tone ring-1 ring-inset ring-tone/30"
                >Kurse (Premium)</UBadge
              >
              <UBadge v-else color="neutral" variant="outline">Kurse</UBadge>
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                :icon="copiedSnippet === 'hookid:' + hook.id ? 'i-lucide-check' : 'i-lucide-copy'"
                class="rounded-full"
                aria-label="Webhook-ID kopieren"
                @click="emit('copy', 'hookid:' + hook.id, hook.id)"
              />
            </div>
            <div
              v-if="canReplayFailedDeliveries(failedDeliveriesCount(hook)) || hook.active"
              class="flex flex-wrap items-center gap-1"
            >
              <UButton
                v-if="canReplayFailedDeliveries(failedDeliveriesCount(hook))"
                size="sm"
                color="warning"
                variant="soft"
                icon="i-lucide-rotate-ccw"
                class="rounded-full"
                :disabled="busy"
                @click="emit('replayDlq', hook)"
              >
                Fehlgeschlagene erneut senden
              </UButton>
              <UButton
                v-if="hook.active"
                size="sm"
                color="neutral"
                variant="ghost"
                class="rounded-full text-danger hover:bg-danger/10 hover:text-danger"
                :disabled="busy"
                @click="emit('requestRevoke', hook)"
              >
                Widerrufen
              </UButton>
            </div>
          </div>
          <p class="text-xs text-muted tabular-nums">
            Schlüssel: {{ hook.integration_label }} · Erstellt: {{ formatDateTimeDe(hook.created_at) }}
          </p>
          <PortalDisclosure
            v-if="hook.deliveries.length"
            :label="
              failedDeliveriesCount(hook)
                ? `Letzte Zustellungen (${hook.deliveries.length}) · ${failedDeliveriesCount(hook)} fehlgeschlagen`
                : `Letzte Zustellungen (${hook.deliveries.length})`
            "
          >
            <div class="grid gap-2 pt-2">
              <PortalToggleGroup
                :model-value="deliveryStatusFilter"
                :items="deliveryFilterChoices"
                label="Zustellungen nach Status filtern"
                @update:model-value="emit('update:deliveryStatusFilter', $event)"
              />
              <ul v-if="filteredDeliveries(hook).length" class="divide-y divide-hairline/70 text-xs">
                <li
                  v-for="delivery in filteredDeliveries(hook)"
                  :key="delivery.id"
                  class="flex flex-wrap items-center justify-between gap-2 py-1.5"
                >
                  <span class="font-mono wrap-anywhere">{{ delivery.event_type }}</span>
                  <div class="flex flex-wrap items-center gap-2 tabular-nums">
                    <UBadge
                      :color="deliveryColor(delivery.state)"
                      :variant="deliveryColor(delivery.state) === 'neutral' ? 'outline' : 'subtle'"
                    >
                      {{ deliveryLabel(delivery.state) }}
                    </UBadge>
                    <span class="text-muted">Versuche: {{ delivery.attempts }}</span>
                    <span class="text-muted">{{ formatDateTimeDe(delivery.occurred_at) }}</span>
                  </div>
                </li>
              </ul>
              <p v-else class="text-xs text-muted">Keine Zustellungen für diesen Statusfilter.</p>
            </div>
          </PortalDisclosure>
        </li>
      </ul>

      <form
        class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/30 p-3"
        @submit.prevent="emit('submit')"
      >
        <p class="font-medium">Neuen Webhook abonnieren</p>
        <p v-if="!eligibleWebhookKeys.length" class="text-xs text-muted">
          Stelle zuerst einen aktiven API-Schlüssel mit Umfang <code>courses.read</code> aus.
        </p>
        <div v-else class="grid gap-3 sm:grid-cols-2">
          <div class="grid gap-1.5">
            <label for="webhook-type" class="text-sm leading-none font-medium select-none">Ereignistyp</label>
            <USelect
              id="webhook-type"
              :model-value="hookType"
              :items="hookTypeItems"
              class="w-full"
              :disabled="busy"
              @update:model-value="emit('update:hookType', $event)"
            />
          </div>
          <div class="grid gap-1.5">
            <label for="webhook-key" class="text-sm leading-none font-medium select-none"
              >API-Schlüssel</label
            >
            <USelect
              id="webhook-key"
              :model-value="hookKeyId || undefined"
              :items="eligibleWebhookKeyItems"
              class="w-full"
              :disabled="busy"
              @update:model-value="emit('update:hookKeyId', typeof $event === 'string' ? $event : '')"
            />
          </div>
          <div class="grid gap-1.5 sm:col-span-2">
            <label for="webhook-destination" class="text-sm leading-none font-medium select-none"
              >Zielalias (vom Betreiber freigegeben)</label
            >
            <UInput
              id="webhook-destination"
              :model-value="hookDestination"
              required
              :maxlength="40"
              placeholder="z. B. kunde-erp-prod"
              class="w-full"
              :disabled="busy"
              @update:model-value="emit('update:hookDestination', String($event ?? ''))"
            />
            <p class="text-xs text-muted">
              1–40 Zeichen, beginnt mit Kleinbuchstabe, danach Kleinbuchstaben, Ziffern oder Bindestrich.
            </p>
          </div>
        </div>
        <div v-if="eligibleWebhookKeys.length" class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            size="sm"
            class="rounded-full"
            :disabled="busy || !hookKeyId || !hookDestination.trim()"
          >
            Webhook abonnieren
          </UButton>
        </div>
      </form>
    </template>
  </div>
</template>
