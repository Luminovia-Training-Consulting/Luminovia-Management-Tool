<script setup lang="ts">
import { computed } from 'vue'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

interface CompanyOptionItem {
  id: string
  name: string
  time_zone: string | null
}

interface CompanyProposalItem {
  id: string
  name: string
  timeZone: string | null
  contactName: string | null
  contactEmail: string | null
  contactPhone: string | null
  venueLabel: string | null
}

interface ChatProtectionItem {
  company: { enabled: boolean; version: number } | null
  global_enforced: boolean
  can_write: boolean
}

const props = withDefaults(
  defineProps<{
    companyId: string
    companies: readonly CompanyOptionItem[]
    fallbackOrganisationName: string
    proposal: CompanyProposalItem | null
    proposalLoading: boolean
    deliveryType: 'online' | 'onsite'
    language: string
    timeZone: string
    venue: string
    archived: boolean
    canEditRunOverrides: boolean
    existingRun?: boolean
    saving: boolean
    chatProtection: ChatProtectionItem | null
    chatSaving: boolean
  }>(),
  { existingRun: true },
)

const emit = defineEmits<{
  'update:companyId': [value: string]
  'update:deliveryType': [value: 'online' | 'onsite']
  'update:language': [value: string]
  'update:timeZone': [value: string]
  'update:venue': [value: string]
  'update:archived': [value: boolean]
  applyProposal: []
  saveRun: []
  toggleChatProtection: [enabled: boolean]
}>()

const companyItems = computed<PortalSelectItem[]>(() => {
  const items: PortalSelectItem[] = [selectItem('Kein Unternehmen (offener Kurs)', '')]
  if (props.companyId && !props.companies.some((company) => company.id === props.companyId)) {
    items.push(selectItem(props.fallbackOrganisationName || props.companyId, props.companyId))
  }
  for (const company of props.companies) {
    items.push(selectItem(company.name, company.id))
  }
  return items
})

const deliveryTypeItems: PortalSelectItem[] = [
  selectItem('Online', 'online'),
  selectItem('Vor Ort', 'onsite'),
]

const languageItems: PortalSelectItem[] = [
  selectItem('Nicht festgelegt', ''),
  selectItem('Deutsch', 'de'),
  selectItem('Englisch', 'en'),
]

function onDeliveryTypeChange(value: unknown) {
  emit('update:deliveryType', value === 'onsite' ? 'onsite' : 'online')
}
</script>

<template>
  <div class="grid gap-4">
    <UAlert
      v-if="!props.canEditRunOverrides"
      color="warning"
      variant="subtle"
      description="Dieser Kurs hat verknüpfte Aufträge. Ein Wechsel des Auftraggebers ist gesperrt, um bestehende Abrechnungen und Zugriffsrechte zu schützen."
    />
    <UFormField
      label="Auftraggeber / Unternehmen"
      :help="
        props.existingRun && props.canEditRunOverrides
          ? 'Der Auftraggeber einer bestehenden Durchführung kann nachträglich nicht geändert werden.'
          : undefined
      "
    >
      <USelect
        :model-value="toSelectValue(props.companyId)"
        :items="companyItems"
        value-key="value"
        label-key="label"
        :disabled="props.saving || !props.canEditRunOverrides || props.existingRun"
        class="w-full"
        @update:model-value="emit('update:companyId', fromSelectValue($event))"
      />
    </UFormField>
    <UCard v-if="props.proposalLoading" :ui="{ body: 'p-4 sm:p-4 text-xs text-muted' }">
      Standardwerte des Unternehmens werden geladen …
    </UCard>
    <UCard
      v-else-if="props.proposal"
      :class="portalCardClass({ accent: 'mint' })"
      :ui="{ body: 'grid gap-2 p-4 sm:p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <p class="font-semibold">Vorschlag aus Unternehmensprofil: {{ props.proposal.name }}</p>
        <UButton
          type="button"
          size="sm"
          color="primary"
          variant="soft"
          class="rounded-full"
          :disabled="props.saving || !props.canEditRunOverrides"
          label="Standardwerte übernehmen"
          @click="emit('applyProposal')"
        />
      </div>
      <dl class="grid gap-1.5 text-xs text-muted sm:grid-cols-2">
        <div>
          <dt class="font-medium text-default">Standard-Ansprechperson</dt>
          <dd>
            {{
              props.proposal.contactName
                ? [props.proposal.contactName, props.proposal.contactEmail, props.proposal.contactPhone]
                    .filter(Boolean)
                    .join(' · ')
                : 'Nicht hinterlegt'
            }}
          </dd>
        </div>
        <div>
          <dt class="font-medium text-default">Zeitzone</dt>
          <dd>{{ props.proposal.timeZone || 'Nicht hinterlegt' }}</dd>
        </div>
        <div class="sm:col-span-2">
          <dt class="font-medium text-default">Standard-Veranstaltungsort</dt>
          <dd>{{ props.proposal.venueLabel || 'Kein Standardort hinterlegt' }}</dd>
        </div>
      </dl>
    </UCard>
    <div class="grid gap-3 sm:grid-cols-3">
      <UFormField label="Durchführungstyp">
        <USelect
          :model-value="toSelectValue(props.deliveryType)"
          :items="deliveryTypeItems"
          value-key="value"
          label-key="label"
          :disabled="props.saving || !props.canEditRunOverrides"
          class="w-full"
          @update:model-value="onDeliveryTypeChange"
        />
      </UFormField>
      <UFormField label="Sprache">
        <USelect
          :model-value="toSelectValue(props.language)"
          :items="languageItems"
          value-key="value"
          label-key="label"
          :disabled="props.saving || !props.canEditRunOverrides"
          class="w-full"
          @update:model-value="emit('update:language', fromSelectValue($event))"
        />
      </UFormField>
      <UFormField label="Zeitzone">
        <UInput
          :model-value="props.timeZone"
          :disabled="props.saving || !props.canEditRunOverrides"
          class="w-full"
          @update:model-value="emit('update:timeZone', String($event ?? ''))"
        />
      </UFormField>
    </div>
    <UFormField label="Veranstaltungsort (Kurzangabe)">
      <UInput
        :model-value="props.venue"
        :maxlength="500"
        :disabled="props.saving || !props.canEditRunOverrides"
        class="w-full"
        @update:model-value="emit('update:venue', String($event ?? ''))"
      />
    </UFormField>
    <UCheckbox
      :model-value="props.archived"
      label="Durchführung archiviert"
      :disabled="props.saving || !props.canEditRunOverrides"
      @update:model-value="emit('update:archived', $event === true)"
    />
    <div v-if="props.canEditRunOverrides" class="flex justify-end">
      <UButton
        type="button"
        :disabled="props.saving"
        label="Durchführung & Auftraggeber speichern"
        @click="emit('saveRun')"
      />
    </div>

    <UCard
      v-if="props.chatProtection"
      :class="portalCardClass({ accent: 'blue' })"
      :ui="{ body: 'grid gap-2.5 p-4 sm:p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="font-display text-sm font-bold tracking-tight">Kurs-Chat-Schutz</h3>
          <p class="text-xs text-muted">
            Steuert, ob Kontaktdaten-Schutz im Kurs-Chat für diesen Kurs aktiv ist.
          </p>
        </div>
        <UBadge
          :color="
            props.chatProtection.company?.enabled || props.chatProtection.global_enforced
              ? 'success'
              : 'neutral'
          "
          variant="subtle"
          :label="
            props.chatProtection.global_enforced
              ? 'Global erzwungen'
              : props.chatProtection.company?.enabled
                ? 'Aktiv'
                : 'Aus'
          "
        />
      </div>
      <UCheckbox
        :model-value="Boolean(props.chatProtection.company?.enabled)"
        label="Schutz für diesen Kurs aktivieren"
        :disabled="
          props.chatSaving || !props.chatProtection.can_write || props.chatProtection.global_enforced
        "
        @update:model-value="emit('toggleChatProtection', $event === true)"
      />
    </UCard>
  </div>
</template>
