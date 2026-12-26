<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import type { CommercialPreset } from '~/lib/training-price'

const props = withDefaults(
  defineProps<{
    presets: readonly CommercialPreset[]
    currency: string
    appliedName?: string
    loading?: boolean
    error?: string
    disabled?: boolean
    manageable?: boolean
    canSavePreset?: boolean
    saving?: boolean
    feedback?: { tone: 'success' | 'error'; message: string }
    title?: string
    defaultOpen?: boolean
    hint?: string
  }>(),
  {
    appliedName: '',
    loading: false,
    error: '',
    disabled: false,
    manageable: false,
    canSavePreset: false,
    saving: false,
    feedback: undefined,
    title: 'Kundenvorlagen',
    defaultOpen: false,
    hint: 'Kundensatz und Berechnungsgrundlage werden aus der Vorlage übernommen, wenn sie hinterlegt sind.',
  },
)

const selectedId = defineModel<string>({ default: '' })
const presetName = defineModel<string>('presetName', { default: '' })

const emit = defineEmits<{
  open: []
  apply: [preset: CommercialPreset]
  clear: []
  retry: []
  'save-new': [name: string]
  'update-preset': [preset: CommercialPreset, name: string]
  archive: [preset: CommercialPreset]
}>()

const confirmingArchive = ref(false)
const controlsBusy = computed(() => props.disabled || props.saving)

const items = computed<PortalSelectItem[]>(() => [
  selectItem('Keine Vorlage ausgewählt', ''),
  ...props.presets.map((preset) => selectItem(`${preset.name} (${preset.currency})`, preset.id)),
])

const selectedPreset = computed(() => props.presets.find((preset) => preset.id === selectedId.value))
const currencyMatches = computed(
  () => !selectedPreset.value || !props.currency || selectedPreset.value.currency === props.currency,
)
const trimmedName = computed(() => presetName.value.trim())
const canCreateNew = computed(
  () =>
    props.manageable &&
    props.canSavePreset &&
    !controlsBusy.value &&
    trimmedName.value.length > 0 &&
    trimmedName.value.length <= 120,
)
const canUpdateSelected = computed(
  () => canCreateNew.value && Boolean(selectedPreset.value) && currencyMatches.value,
)

watch(selectedId, () => {
  confirmingArchive.value = false
  if (props.manageable && selectedPreset.value) presetName.value = selectedPreset.value.name
})

function onSelect(value: unknown) {
  selectedId.value = fromSelectValue(value)
}

function onToggle(open: boolean) {
  if (open) emit('open')
}

function onConfirmArchive() {
  if (!selectedPreset.value) return
  confirmingArchive.value = false
  emit('archive', selectedPreset.value)
}
</script>

<template>
  <PortalDisclosure :label="title" :default-open="defaultOpen" content-class="grid gap-3" @toggle="onToggle">
    <AsyncState v-if="loading" state="loading" variant="rows" :count="1" />
    <UAlert
      v-else-if="error"
      color="error"
      variant="subtle"
      role="alert"
      orientation="horizontal"
      :description="error"
    >
      <template #actions>
        <UButton
          color="neutral"
          variant="outline"
          size="xs"
          class="rounded-full"
          :disabled="controlsBusy"
          @click="emit('retry')"
        >
          Erneut laden
        </UButton>
      </template>
    </UAlert>

    <div class="grid gap-3" :class="manageable ? 'sm:grid-cols-2' : ''">
      <FieldLabel label="Vorlage wählen" :hint="!manageable ? hint : undefined">
        <USelect
          :model-value="toSelectValue(selectedId)"
          :items="items"
          value-key="value"
          label-key="label"
          :disabled="controlsBusy || loading"
          class="w-full"
          @update:model-value="onSelect"
        />
      </FieldLabel>

      <FieldLabel v-if="manageable" label="Name der Kundenvorlage" hint="Maximal 120 Zeichen.">
        <UInput
          v-model="presetName"
          :maxlength="120"
          :disabled="controlsBusy"
          placeholder="z. B. Standard Präsenz EUR"
          class="w-full"
        />
      </FieldLabel>
    </div>

    <p v-if="!loading && !error && !presets.length" class="text-xs text-muted">
      Für diesen Kunden sind noch keine aktiven Vorlagen gespeichert.
    </p>

    <UAlert
      v-if="selectedPreset && !currencyMatches"
      color="warning"
      variant="subtle"
      role="status"
      description="Diese Vorlage gilt für eine andere Währung."
    />

    <UAlert v-if="appliedName" color="info" variant="subtle" role="status">
      <template #description>
        Konditionen aus „{{ appliedName }}“ übernommen. Die Werte bleiben bearbeitbar.
      </template>
    </UAlert>

    <UAlert
      v-if="feedback"
      :color="feedback.tone === 'error' ? 'error' : 'success'"
      variant="subtle"
      :role="feedback.tone === 'error' ? 'alert' : 'status'"
      :description="feedback.message"
    />

    <div class="flex flex-wrap gap-2">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-copy-plus"
        class="rounded-full"
        :disabled="!selectedPreset || !currencyMatches || controlsBusy"
        @click="selectedPreset && emit('apply', selectedPreset)"
      >
        {{ manageable ? 'Bausteine aus Vorlage übernehmen' : 'Kundenvorlage übernehmen' }}
      </UButton>
      <UButton
        v-if="appliedName"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :disabled="controlsBusy"
        @click="emit('clear')"
      >
        Kundenvorlage lösen
      </UButton>
      <template v-if="manageable">
        <UButton
          type="button"
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-bookmark-plus"
          class="rounded-full"
          :loading="saving"
          :disabled="!canCreateNew"
          @click="emit('save-new', trimmedName)"
        >
          Als neue Vorlage speichern
        </UButton>
        <UButton
          v-if="selectedPreset"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-save"
          class="rounded-full"
          :disabled="!canUpdateSelected"
          @click="emit('update-preset', selectedPreset, trimmedName)"
        >
          Ausgewählte Vorlage aktualisieren
        </UButton>
        <template v-if="selectedPreset && !confirmingArchive">
          <UButton
            type="button"
            color="error"
            variant="ghost"
            size="sm"
            icon="i-lucide-archive"
            class="rounded-full"
            :disabled="controlsBusy"
            @click="confirmingArchive = true"
          >
            Vorlage archivieren
          </UButton>
        </template>
        <template v-else-if="selectedPreset && confirmingArchive">
          <UButton
            type="button"
            color="error"
            variant="solid"
            size="sm"
            class="rounded-full"
            :loading="saving"
            :disabled="controlsBusy"
            @click="onConfirmArchive"
          >
            Archivierung bestätigen
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="controlsBusy"
            @click="confirmingArchive = false"
          >
            Abbrechen
          </UButton>
        </template>
      </template>
    </div>
  </PortalDisclosure>
</template>
