<script setup lang="ts">
import { computed } from 'vue'
import { brandColorPresets } from '~/lib/admin'
import { fromSelectValue } from '~/lib/select-items'
import {
  localeItems,
  purposeItems,
  readDraftField,
  safeThemeColor,
  themeItems,
  type DraftFieldMode,
} from '~/composables/admin/useAdminCustomerWizard'

const props = defineProps<{
  parsedObject: Record<string, unknown>
  fieldErrors: Record<string, string>
  busy: boolean
}>()

const emit = defineEmits<{
  updateField: [path: readonly string[], value: string, mode?: DraftFieldMode]
  regenerateRequestId: []
}>()

const field = (path: readonly string[]) => readDraftField(props.parsedObject, path)
const rawColor = computed(() => field(['branding', 'theme_color']))
const previewColor = computed(() => safeThemeColor(rawColor.value))
const previewName = computed(() => field(['branding', 'name']) || 'Markenvorschau')
const previewShort = computed(() => field(['branding', 'short_name']) || 'Kurzname')
const previewPurpose = computed(() => (field(['purpose']) === 'customer' ? 'Kunde' : 'Probe'))
const previewTheme = computed(() => field(['branding', 'theme']) || 'light')
</script>

<template>
  <div class="grid gap-4">
    <div
      class="overflow-hidden rounded-xl border border-hairline bg-surface-muted/35"
      aria-label="Live-Vorschau Markenkopf"
    >
      <svg viewBox="0 0 100 2" preserveAspectRatio="none" class="block h-1.5 w-full" aria-hidden="true">
        <rect width="100" height="2" :fill="previewColor" />
      </svg>
      <div class="flex flex-wrap items-center gap-3 px-4 py-3">
        <svg viewBox="0 0 32 32" class="size-8 shrink-0 rounded-lg" aria-hidden="true">
          <rect width="32" height="32" rx="8" :fill="previewColor" />
        </svg>
        <div class="min-w-0 flex-1">
          <p class="truncate font-display text-sm font-semibold">{{ previewName }}</p>
          <p class="text-xs text-muted tabular-nums">
            {{ previewShort }} · {{ previewTheme }} · {{ previewColor }}
          </p>
        </div>
        <UBadge :color="field(['purpose']) === 'customer' ? 'primary' : 'neutral'" variant="soft">
          {{ previewPurpose }}
        </UBadge>
      </div>
    </div>

    <div class="grid gap-3 sm:grid-cols-2">
      <UFormField
        label="Verwendungszweck"
        description="Bei „customer“ werden lokale und Beispiel-Domains abgelehnt."
        :error="fieldErrors['purpose']"
      >
        <USelect
          id="wl-purpose"
          :model-value="field(['purpose']) || undefined"
          :items="purposeItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['purpose'], fromSelectValue($event))"
        />
      </UFormField>

      <UFormField label="Rechtlicher Kundenname" :error="fieldErrors['legal_customer_name']">
        <UInput
          id="wl-legal-name"
          :model-value="field(['legal_customer_name'])"
          maxlength="120"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['legal_customer_name'], String($event ?? ''))"
        />
      </UFormField>

      <UFormField label="Anzeigename (Branding)" :error="fieldErrors['branding.name']">
        <UInput
          id="wl-brand-name"
          :model-value="field(['branding', 'name'])"
          maxlength="72"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['branding', 'name'], String($event ?? ''))"
        />
      </UFormField>

      <UFormField label="Kurzname" :error="fieldErrors['branding.short_name']">
        <UInput
          id="wl-brand-short"
          :model-value="field(['branding', 'short_name'])"
          maxlength="20"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['branding', 'short_name'], String($event ?? ''))"
        />
      </UFormField>

      <UFormField label="Farbschema" :error="fieldErrors['branding.theme']">
        <USelect
          id="wl-brand-theme"
          :model-value="field(['branding', 'theme']) || undefined"
          :items="themeItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['branding', 'theme'], fromSelectValue($event))"
        />
      </UFormField>

      <UFormField
        label="Designfarbe (Hex)"
        description="Raute und sechs Hexadezimalstellen."
        :error="fieldErrors['branding.theme_color']"
      >
        <UInput
          id="wl-brand-color"
          :model-value="rawColor"
          maxlength="7"
          placeholder="Standard-Primärfarbe"
          class="w-full font-mono"
          :disabled="busy"
          @update:model-value="emit('updateField', ['branding', 'theme_color'], String($event ?? ''))"
        />
      </UFormField>
    </div>

    <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Farbvorlagen">
      <UButton
        v-for="preset in brandColorPresets"
        :key="preset.value"
        type="button"
        size="sm"
        :color="rawColor.toLowerCase() === preset.value ? 'primary' : 'neutral'"
        :variant="rawColor.toLowerCase() === preset.value ? 'soft' : 'outline'"
        class="rounded-full"
        :disabled="busy"
        :aria-pressed="rawColor.toLowerCase() === preset.value"
        @click="emit('updateField', ['branding', 'theme_color'], preset.value)"
      >
        <svg viewBox="0 0 16 16" class="size-3.5 shrink-0 rounded-full" aria-hidden="true">
          <rect width="16" height="16" rx="8" :fill="preset.value" />
        </svg>
        {{ preset.label }}
      </UButton>
    </div>

    <USeparator />

    <div class="grid gap-3 sm:grid-cols-2">
      <UFormField label="Sprache" :error="fieldErrors['preferences.locale']">
        <USelect
          id="wl-locale"
          :model-value="field(['preferences', 'locale']) || undefined"
          :items="localeItems"
          value-key="value"
          label-key="label"
          placeholder="Bitte auswählen"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['preferences', 'locale'], fromSelectValue($event))"
        />
      </UFormField>

      <UFormField label="Zeitzone (IANA)" :error="fieldErrors['preferences.time_zone']">
        <UInput
          id="wl-tz"
          :model-value="field(['preferences', 'time_zone'])"
          maxlength="80"
          placeholder="Europe/Berlin"
          class="w-full"
          :disabled="busy"
          @update:model-value="emit('updateField', ['preferences', 'time_zone'], String($event ?? ''))"
        />
      </UFormField>

      <UFormField
        label="Anfrage-ID (UUIDv4)"
        description="Eindeutige Kennung für den Bereitstellungsentwurf (Schema-Version 1)."
        :error="fieldErrors['request_id']"
        class="sm:col-span-2"
      >
        <div class="flex flex-wrap gap-2">
          <UInput
            id="wl-request-id"
            :model-value="field(['request_id'])"
            maxlength="36"
            class="min-w-60 flex-1 font-mono text-xs"
            :disabled="busy"
            @update:model-value="emit('updateField', ['request_id'], String($event ?? ''))"
          />
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            icon="i-lucide-refresh-cw"
            class="rounded-full"
            :disabled="busy"
            @click="emit('regenerateRequestId')"
          >
            Neue ID
          </UButton>
        </div>
      </UFormField>
    </div>
  </div>
</template>
