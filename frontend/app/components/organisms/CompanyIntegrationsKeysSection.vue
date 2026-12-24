<script setup lang="ts">
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  INTEGRATION_SCOPE_LABELS,
  type IntegrationKey,
  type IntegrationScope,
} from '~/lib/company-integrations'
import { formatDateTimeDe } from '~/lib/format-cache'

defineProps<{
  totalKeys: number
  filteredKeys: readonly IntegrationKey[]
  keyFilter: 'all' | 'active' | 'revoked'
  keyFilterChoices: readonly ToggleGroupChoice[]
  keySearch: string
  selectedKeyIds: ReadonlySet<string>
  selectedKeyCount: number
  activeFilteredCount: number
  allActiveSelected: boolean
  busy: boolean
  copiedSnippet: string
  rotatingKey?: IntegrationKey
  keyLabel: string
  keyScope: IntegrationScope
  keyExpiryDate: string
  minExpiryDate: string
  maxExpiryDate: string
}>()

const emit = defineEmits<{
  'update:keyFilter': [value: unknown]
  'update:keySearch': [value: string]
  selectAllActive: []
  clearSelection: []
  openBulkRevoke: []
  toggleSelect: [id: string, selected: boolean]
  copy: [kind: string, text: string]
  startRotate: [key: IntegrationKey]
  requestRevoke: [key: IntegrationKey]
  'update:keyLabel': [value: string]
  'update:keyScope': [value: unknown]
  'update:keyExpiryDate': [value: string]
  submit: []
  cancelRotate: []
}>()

const keyScopeItems = Object.entries(INTEGRATION_SCOPE_LABELS).map(([value, label]) => ({
  label,
  value,
}))
</script>

<template>
  <div class="grid gap-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-key-round" class="size-4 text-muted-foreground" aria-hidden="true" />
        <h4 class="font-semibold">API-Schlüssel</h4>
      </div>
      <PortalToggleGroup
        v-if="totalKeys > 0"
        :model-value="keyFilter"
        :items="keyFilterChoices"
        label="API-Schlüssel filtern"
        @update:model-value="emit('update:keyFilter', $event)"
      />
    </div>
    <SearchField
      v-if="totalKeys > 0"
      :model-value="keySearch"
      label="API-Schlüssel durchsuchen"
      placeholder="Bezeichnung, Umfang oder ID"
      :disabled="busy"
      @update:model-value="emit('update:keySearch', $event)"
    />
    <div
      v-if="activeFilteredCount > 0"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
    >
      <span class="font-medium tabular-nums">{{ selectedKeyCount }} ausgewählt</span>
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
        v-if="selectedKeyCount > 0"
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
        v-if="selectedKeyCount > 0"
        size="sm"
        color="error"
        variant="solid"
        icon="i-lucide-trash-2"
        class="rounded-full"
        :disabled="busy"
        @click="emit('openBulkRevoke')"
      >
        Auswahl widerrufen ({{ selectedKeyCount }})
      </UButton>
    </div>
    <AsyncState v-if="totalKeys === 0" state="empty" message="Noch keine API-Schlüssel vorhanden." />
    <AsyncState
      v-else-if="!filteredKeys.length"
      state="empty"
      message="Keine API-Schlüssel für diesen Filter."
    />
    <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline">
      <li v-for="item in filteredKeys" :key="item.id" class="list-row-virtual grid gap-2 p-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex min-w-0 flex-wrap items-center gap-2">
            <UCheckbox
              v-if="!item.revoked_at"
              :model-value="selectedKeyIds.has(item.id)"
              :disabled="busy"
              :aria-label="'API-Schlüssel auswählen: ' + item.label"
              class="shrink-0"
              @update:model-value="emit('toggleSelect', item.id, $event === true)"
            />
            <strong class="font-medium wrap-anywhere">{{ item.label }}</strong>
            <UBadge color="neutral" variant="outline">{{ item.scope }}</UBadge>
            <UBadge v-if="item.revoked_at" color="error" variant="subtle">Widerrufen</UBadge>
            <UBadge v-else color="success" variant="subtle">Aktiv</UBadge>
            <UBadge v-if="item.webhook_eligible && !item.revoked_at" color="neutral" variant="soft">
              Webhook-fähig
            </UBadge>
            <UButton
              type="button"
              size="sm"
              square
              color="neutral"
              variant="ghost"
              :icon="copiedSnippet === 'keyid:' + item.id ? 'i-lucide-check' : 'i-lucide-copy'"
              class="rounded-full"
              aria-label="Schlüssel-ID kopieren"
              @click="emit('copy', 'keyid:' + item.id, item.id)"
            />
          </div>
          <div v-if="!item.revoked_at" class="flex flex-wrap gap-1.5">
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="emit('startRotate', item)"
            >
              Rotieren
            </UButton>
            <UButton
              size="sm"
              color="neutral"
              variant="ghost"
              class="rounded-full text-danger hover:bg-danger/10 hover:text-danger"
              :disabled="busy"
              @click="emit('requestRevoke', item)"
            >
              Widerrufen
            </UButton>
          </div>
        </div>
        <p class="text-xs text-muted-foreground tabular-nums">
          Erstellt: {{ formatDateTimeDe(item.created_at) }}
          <span v-if="item.expires_at"> · Gültig bis: {{ formatDateTimeDe(item.expires_at) }}</span>
          <span v-else> · Unbefristet</span>
          <span v-if="item.last_used_at"> · Zuletzt genutzt: {{ formatDateTimeDe(item.last_used_at) }}</span>
          <span> · v{{ item.version }}</span>
        </p>
      </li>
    </ul>

    <form
      class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/30 p-3"
      @submit.prevent="emit('submit')"
    >
      <p class="font-medium">
        {{ rotatingKey ? `API-Schlüssel rotieren: ${rotatingKey.label}` : 'Neuen API-Schlüssel ausstellen' }}
      </p>
      <div class="grid gap-3 sm:grid-cols-2">
        <div class="grid gap-1.5">
          <label for="integration-key-label" class="text-sm leading-none font-medium select-none"
            >Bezeichnung</label
          >
          <UInput
            id="integration-key-label"
            :model-value="keyLabel"
            required
            :maxlength="120"
            placeholder="z. B. ERP-Synchronisation"
            class="w-full"
            :disabled="busy"
            @update:model-value="emit('update:keyLabel', String($event ?? ''))"
          />
        </div>
        <div class="grid gap-1.5">
          <label for="integration-key-scope" class="text-sm leading-none font-medium select-none"
            >Berechtigungsumfang</label
          >
          <USelect
            id="integration-key-scope"
            :model-value="keyScope"
            :items="keyScopeItems"
            class="w-full"
            :disabled="busy || Boolean(rotatingKey)"
            @update:model-value="emit('update:keyScope', $event)"
          />
        </div>
        <div class="grid gap-1.5 sm:col-span-2">
          <label for="integration-key-expiry" class="text-sm leading-none font-medium select-none"
            >Ablaufdatum (optional, max. 180 Tage)</label
          >
          <UInput
            id="integration-key-expiry"
            :model-value="keyExpiryDate"
            type="date"
            :min="minExpiryDate"
            :max="maxExpiryDate"
            class="w-full"
            :disabled="busy"
            @update:model-value="emit('update:keyExpiryDate', String($event ?? ''))"
          />
        </div>
      </div>
      <div class="flex flex-wrap gap-2">
        <UButton type="submit" size="sm" class="rounded-full" :disabled="busy || !keyLabel.trim()">
          {{ rotatingKey ? 'Rotation durchführen' : 'Schlüssel ausstellen' }}
        </UButton>
        <UButton
          v-if="rotatingKey"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('cancelRotate')"
        >
          Abbrechen
        </UButton>
      </div>
    </form>

    <slot />
  </div>
</template>
