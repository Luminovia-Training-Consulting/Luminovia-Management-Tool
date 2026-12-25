<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { AUDIT_DATE_PRESETS } from '~/composables/admin/useAdminAudit'
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  from: string
  to: string
  action: string
  search: string
  actorFilter: string
  resourceKindFilter: string
  actionSelectItems: PortalSelectItem[]
  actorSelectItems: PortalSelectItem[]
  resourceKindSelectItems: PortalSelectItem[]
  hasActorOptions: boolean
  hasResourceKindOptions: boolean
  fullRangeCapped: boolean
  fullRangeBusy: boolean
  busy: boolean
  clearing: boolean
  activeFilterCount: number
  exportDisabled: boolean
  isPresetActive: (days: number) => boolean
}>()

const emit = defineEmits<{
  'update:from': [value: string]
  'update:to': [value: string]
  'update:action': [value: string]
  'update:search': [value: string]
  submit: []
  applyPreset: [days: number]
  localFilterChange: [kind: 'actor' | 'resource', raw: unknown]
  reset: []
  download: [format: 'json' | 'csv']
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'p-4' }">
    <form class="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-4" @submit.prevent="emit('submit')">
      <div class="flex flex-wrap items-center gap-1.5 sm:col-span-2 xl:col-span-4">
        <span class="me-1 text-xs font-medium text-muted">Zeitraum:</span>
        <UButton
          v-for="preset in AUDIT_DATE_PRESETS"
          :key="preset.days"
          type="button"
          size="sm"
          :color="isPresetActive(preset.days) ? 'primary' : 'neutral'"
          :variant="isPresetActive(preset.days) ? 'soft' : 'outline'"
          :title="preset.title"
          class="rounded-full"
          :disabled="busy || clearing"
          @click="emit('applyPreset', preset.days)"
        >
          {{ preset.label }}
        </UButton>
      </div>
      <label class="grid gap-1 text-sm font-medium"
        >Von<UInput
          :model-value="from"
          type="date"
          required
          @update:model-value="emit('update:from', String($event ?? ''))"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Bis<UInput
          :model-value="to"
          type="date"
          required
          @update:model-value="emit('update:to', String($event ?? ''))"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Aktion<USelect
          :model-value="toSelectValue(action)"
          :items="actionSelectItems"
          value-key="value"
          label-key="label"
          @update:model-value="emit('update:action', fromSelectValue($event))"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Suche<SearchField
          :model-value="search"
          label="Protokoll durchsuchen"
          maxlength="160"
          placeholder="Person oder Vorgang"
          @update:model-value="emit('update:search', $event)"
      /></label>
      <label v-if="hasActorOptions" class="grid gap-1 text-sm font-medium"
        >{{ fullRangeCapped ? 'Akteur (nur Seite)' : 'Akteur'
        }}<USelect
          :model-value="toSelectValue(actorFilter)"
          :items="actorSelectItems"
          value-key="value"
          label-key="label"
          :disabled="fullRangeBusy"
          @update:model-value="emit('localFilterChange', 'actor', $event)"
      /></label>
      <label v-if="hasResourceKindOptions" class="grid gap-1 text-sm font-medium"
        >{{ fullRangeCapped ? 'Ressourcentyp (nur Seite)' : 'Ressourcentyp'
        }}<USelect
          :model-value="toSelectValue(resourceKindFilter)"
          :items="resourceKindSelectItems"
          value-key="value"
          label-key="label"
          :disabled="fullRangeBusy"
          @update:model-value="emit('localFilterChange', 'resource', $event)"
      /></label>
      <div class="flex flex-wrap items-center gap-2 sm:col-span-2 xl:col-span-4">
        <UButton type="submit" color="primary" class="rounded-full" :disabled="busy || clearing">
          Filter anwenden
        </UButton>
        <UButton
          v-if="activeFilterCount > 0"
          type="button"
          color="neutral"
          variant="ghost"
          icon="i-lucide-rotate-ccw"
          class="rounded-full"
          :disabled="busy || clearing"
          @click="emit('reset')"
        >
          Filter zurücksetzen
        </UButton>
        <UBadge v-if="activeFilterCount > 0" color="info" variant="subtle" class="tabular-nums">
          {{ activeFilterCount }} Filter aktiv
        </UBadge>
        <ExportButton format="json" :disabled="exportDisabled" @click="emit('download', 'json')"
          >Gefiltertes JSON laden</ExportButton
        >
        <ExportButton format="csv" :disabled="exportDisabled" @click="emit('download', 'csv')"
          >CSV exportieren</ExportButton
        >
      </div>
    </form>
  </UCard>
</template>
