<script setup lang="ts">
import { fromSelectValue } from '~/lib/select-items'
import {
  domainStatusItems,
  editionItems,
  readDraftField,
  tlsItems,
  type DraftFieldMode,
} from '~/composables/admin/useAdminCustomerWizard'

const props = defineProps<{
  parsedObject: Record<string, unknown>
  fieldErrors: Record<string, string>
  busy: boolean
}>()

const emit = defineEmits<{
  updateField: [path: readonly string[], value: string, mode?: DraftFieldMode]
}>()

const field = (path: readonly string[]) => readDraftField(props.parsedObject, path)
</script>

<template>
  <div class="grid gap-4">
    <div class="grid gap-3 sm:grid-cols-2">
      <UFormField label="Edition" :error="fieldErrors['target.edition']">
        <USelect
          id="wl-edition"
          :model-value="field(['target', 'edition']) || undefined"
          :items="editionItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['target', 'edition'], fromSelectValue($event))"
        />
      </UFormField>

      <UFormField label="Domain-Status" :error="fieldErrors['target.domain_status']">
        <USelect
          id="wl-domain-status"
          :model-value="field(['target', 'domain_status']) || undefined"
          :items="domainStatusItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['target', 'domain_status'], fromSelectValue($event))"
        />
      </UFormField>

      <UFormField
        label="Portal-Origin (HTTPS)"
        description="Nur HTTPS-Origin ohne Pfad. Herstellerdomains sind ausgeschlossen."
        :error="fieldErrors['target.portal_origin']"
        class="sm:col-span-2"
      >
        <UInput
          id="wl-origin"
          type="url"
          :model-value="field(['target', 'portal_origin'])"
          maxlength="261"
          placeholder="https://academy.beispiel.de"
          class="w-full font-mono text-sm"
          :disabled="busy"
          @update:model-value="emit('updateField', ['target', 'portal_origin'], String($event ?? ''))"
        />
      </UFormField>

      <UFormField label="TLS-Modus" :error="fieldErrors['target.tls']">
        <USelect
          id="wl-tls"
          :model-value="field(['target', 'tls']) || undefined"
          :items="tlsItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['target', 'tls'], fromSelectValue($event))"
        />
      </UFormField>

      <UFormField label="Datenregion" :error="fieldErrors['target.data_region']">
        <UInput
          id="wl-region"
          :model-value="field(['target', 'data_region'])"
          maxlength="63"
          placeholder="eu-central-1"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['target', 'data_region'], String($event ?? ''))"
        />
      </UFormField>

      <UFormField
        label="Laufzeitverzeichnis"
        description="Absoluter Pfad außerhalb reservierter Systemverzeichnisse."
        :error="fieldErrors['target.runtime_directory']"
      >
        <UInput
          id="wl-runtime-dir"
          :model-value="field(['target', 'runtime_directory'])"
          maxlength="240"
          placeholder="/srv/academy-customer"
          class="w-full font-mono text-sm"
          :disabled="busy"
          @update:model-value="emit('updateField', ['target', 'runtime_directory'], String($event ?? ''))"
        />
      </UFormField>

      <UFormField label="Host-Referenz" :error="fieldErrors['target.host_reference']">
        <UInput
          id="wl-host-ref"
          :model-value="field(['target', 'host_reference'])"
          maxlength="120"
          placeholder="host-01"
          class="w-full font-mono text-sm"
          :disabled="busy"
          @update:model-value="emit('updateField', ['target', 'host_reference'], String($event ?? ''))"
        />
      </UFormField>
    </div>

    <UAlert
      color="info"
      variant="subtle"
      icon="i-lucide-info"
      title="Öffentliche Rechts- und Support-Links"
      description="Das strikte Einrichtungsschema (academy_customer_setup) speichert keine öffentlichen Link-URLs für Impressum, Datenschutz, Nutzungsbedingungen oder Hilfe. Diese Links werden direkt auf der jeweiligen Academy-Installation unter „Erscheinungsbild“ gepflegt."
    />
    <div class="flex flex-wrap gap-2">
      <UButton
        to="/admin/platform/branding"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-external-link"
        class="rounded-full"
      >
        Erscheinungsbild öffnen
      </UButton>
    </div>
  </div>
</template>
