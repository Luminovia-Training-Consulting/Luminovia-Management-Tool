<script setup lang="ts">
import { computed } from 'vue'
import {
  readDraftField,
  safeThemeColor,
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
const previewColor = computed(() => safeThemeColor(field(['branding', 'theme_color'])))
const brandName = computed(() => field(['branding', 'name']) || 'Unbenannte Akademie')
const shortName = computed(() => field(['branding', 'short_name']) || 'Kurzname')
const assetsRef = computed(() => field(['branding', 'approved_assets_reference']))
</script>

<template>
  <div class="grid gap-4">
    <UFormField
      label="Referenz freigegebener Assets"
      description="Kennung des freigegebenen Medienpakets für die signierte Bereitstellung (max. 120 Zeichen)."
      :error="fieldErrors['branding.approved_assets_reference']"
    >
      <UInput
        id="wl-assets-ref"
        :model-value="assetsRef"
        maxlength="120"
        placeholder="brand-assets-v1"
        class="w-full font-mono text-sm"
        :disabled="busy"
        @update:model-value="
          emit('updateField', ['branding', 'approved_assets_reference'], String($event ?? ''))
        "
      />
    </UFormField>

    <div class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/30 p-4 sm:grid-cols-2">
      <div class="flex items-center gap-3">
        <svg viewBox="0 0 48 48" class="size-12 shrink-0 rounded-xl" aria-hidden="true">
          <rect width="48" height="48" rx="12" :fill="previewColor" />
        </svg>
        <div class="min-w-0">
          <p class="text-xs font-medium text-muted">Farbsymbol-Vorschau</p>
          <p class="truncate font-display text-sm font-semibold">{{ brandName }}</p>
          <p class="truncate text-xs text-muted tabular-nums">{{ shortName }}</p>
        </div>
      </div>
      <div class="grid content-center gap-1 text-xs text-muted">
        <p class="font-medium text-default">Hinterlegte Asset-Referenz</p>
        <p class="font-mono break-all">{{ assetsRef || 'Noch nicht angegeben' }}</p>
      </div>
    </div>

    <UAlert
      color="info"
      variant="subtle"
      icon="i-lucide-image"
      title="Logo- und App-Symbol-Upload"
      description="Dieser Einrichtungsentwurf enthält ausschließlich die Referenzkennung (approved_assets_reference) und nimmt keine PNG-Dateien entgegen. Öffentliches Logo und PWA-App-Symbol werden direkt in der dedizierten Academy-Installation unter „Erscheinungsbild“ hochgeladen, geprüft oder zurückgesetzt."
    />

    <div class="flex flex-wrap gap-2">
      <UButton
        to="/admin/platform/branding"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-palette"
        class="rounded-full"
      >
        Zum Erscheinungsbild
      </UButton>
    </div>
  </div>
</template>
