<script setup lang="ts">
import { computed } from 'vue'
import { fromSelectValue, toSelectValue } from '~/lib/select-items'
import {
  CUSTOMER_DRAFT_MAX_API_RPM,
  formatBytesReadable,
  lmsPackageItems,
  readDraftField,
  smtpModeItems,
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
const readableStorage = computed(() => formatBytesReadable(field(['licence', 'limits', 'storage_bytes'])))
</script>

<template>
  <div class="grid gap-4">
    <section class="grid gap-3">
      <h3 class="font-display text-sm font-semibold">Erste Administration & Support</h3>
      <div class="grid gap-3 sm:grid-cols-2">
        <UFormField
          label="E-Mail erste Administration"
          description="Muss als Unternehmenskontakt hinterlegt sein."
          :error="fieldErrors['initial_administrator.email']"
        >
          <UInput
            id="wl-admin-email"
            type="email"
            :model-value="field(['initial_administrator', 'email'])"
            maxlength="254"
            class="w-full"
            :disabled="busy"
            @update:model-value="
              emit('updateField', ['initial_administrator', 'email'], String($event ?? ''))
            "
          />
        </UFormField>

        <UFormField
          label="Benutzername erste Administration (optional)"
          description="Leer lassen, um null zu speichern."
          :error="fieldErrors['initial_administrator.username']"
        >
          <UInput
            id="wl-admin-username"
            :model-value="field(['initial_administrator', 'username'])"
            maxlength="32"
            placeholder="Optional"
            class="w-full"
            :disabled="busy"
            @update:model-value="
              emit(
                'updateField',
                ['initial_administrator', 'username'],
                String($event ?? ''),
                'nullable-string',
              )
            "
          />
        </UFormField>

        <UFormField label="Support-Vertragsreferenz" :error="fieldErrors['support.agreement_reference']">
          <UInput
            id="wl-support-ref"
            :model-value="field(['support', 'agreement_reference'])"
            maxlength="120"
            class="w-full font-mono text-sm"
            :disabled="busy"
            @update:model-value="
              emit('updateField', ['support', 'agreement_reference'], String($event ?? ''))
            "
          />
        </UFormField>

        <UFormField label="Support-Kontakt-E-Mail" :error="fieldErrors['support.contact_email']">
          <UInput
            id="wl-support-email"
            type="email"
            :model-value="field(['support', 'contact_email'])"
            maxlength="254"
            class="w-full"
            :disabled="busy"
            @update:model-value="emit('updateField', ['support', 'contact_email'], String($event ?? ''))"
          />
        </UFormField>
      </div>
    </section>

    <USeparator />

    <section class="grid gap-3">
      <h3 class="font-display text-sm font-semibold">Betrieb & Aufbewahrung</h3>
      <div class="grid gap-3 sm:grid-cols-2">
        <UFormField label="SMTP-Modus" :error="fieldErrors['smtp_mode']">
          <USelect
            id="wl-smtp-mode"
            :model-value="field(['smtp_mode']) || undefined"
            :items="smtpModeItems"
            value-key="value"
            label-key="label"
            class="w-full"
            :disabled="busy"
            @update:model-value="emit('updateField', ['smtp_mode'], fromSelectValue($event))"
          />
        </UFormField>

        <UFormField label="Backup-Aufbewahrung (Tage)" :error="fieldErrors['backup_retention_days']">
          <UInput
            id="wl-backup-days"
            type="number"
            min="1"
            step="1"
            :model-value="field(['backup_retention_days'])"
            class="w-full tabular-nums"
            :disabled="busy"
            @update:model-value="
              emit('updateField', ['backup_retention_days'], String($event ?? ''), 'number')
            "
          />
        </UFormField>
      </div>
    </section>

    <USeparator />

    <section class="grid gap-3">
      <h3 class="font-display text-sm font-semibold">Lizenz & Limits</h3>
      <div class="grid gap-3 sm:grid-cols-2">
        <UFormField
          label="Release-Commit (SHA-1)"
          description="40 hexadezimale Zeichen, nicht ausschließlich Nullen."
          :error="fieldErrors['licence.release_commit']"
          class="sm:col-span-2"
        >
          <UInput
            id="wl-release-commit"
            :model-value="field(['licence', 'release_commit'])"
            maxlength="40"
            class="w-full font-mono text-xs"
            :disabled="busy"
            @update:model-value="emit('updateField', ['licence', 'release_commit'], String($event ?? ''))"
          />
        </UFormField>

        <UFormField
          label="LMS-Paket (optional)"
          description="Wenn nicht festgelegt, wird die Eigenschaft im JSON ausgelassen."
          :error="fieldErrors['licence.lms_package']"
        >
          <USelect
            id="wl-lms-package"
            :model-value="toSelectValue(field(['licence', 'lms_package']))"
            :items="lmsPackageItems"
            value-key="value"
            label-key="label"
            class="w-full"
            :disabled="busy"
            @update:model-value="
              emit('updateField', ['licence', 'lms_package'], fromSelectValue($event), 'optional-string')
            "
          />
        </UFormField>

        <UFormField label="Lizenzierte Plätze" :error="fieldErrors['licence.limits.seat_count']">
          <UInput
            id="wl-seats"
            type="number"
            min="1"
            step="1"
            :model-value="field(['licence', 'limits', 'seat_count'])"
            class="w-full tabular-nums"
            :disabled="busy"
            @update:model-value="
              emit('updateField', ['licence', 'limits', 'seat_count'], String($event ?? ''), 'number')
            "
          />
        </UFormField>

        <UFormField
          label="Speicherlimit (Bytes)"
          :description="
            readableStorage ? `Entspricht ca. ${readableStorage}.` : 'Positive Ganzzahl in Bytes.'
          "
          :error="fieldErrors['licence.limits.storage_bytes']"
        >
          <UInput
            id="wl-storage-bytes"
            type="number"
            min="1"
            step="1"
            :model-value="field(['licence', 'limits', 'storage_bytes'])"
            class="w-full tabular-nums"
            :disabled="busy"
            @update:model-value="
              emit('updateField', ['licence', 'limits', 'storage_bytes'], String($event ?? ''), 'number')
            "
          />
        </UFormField>

        <UFormField
          label="API-Anfragen pro Minute"
          :description="`Max. ${CUSTOMER_DRAFT_MAX_API_RPM.toLocaleString('de-DE')}.`"
          :error="fieldErrors['licence.limits.api_requests_per_minute']"
        >
          <UInput
            id="wl-api-rpm"
            type="number"
            min="1"
            :max="CUSTOMER_DRAFT_MAX_API_RPM"
            step="1"
            :model-value="field(['licence', 'limits', 'api_requests_per_minute'])"
            class="w-full tabular-nums"
            :disabled="busy"
            @update:model-value="
              emit(
                'updateField',
                ['licence', 'limits', 'api_requests_per_minute'],
                String($event ?? ''),
                'number',
              )
            "
          />
        </UFormField>
      </div>
    </section>
  </div>
</template>
