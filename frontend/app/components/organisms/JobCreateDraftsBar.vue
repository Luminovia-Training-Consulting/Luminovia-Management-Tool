<script setup lang="ts">
import { computed, ref } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import type { OfferCreatorDraft } from '~/lib/job-create'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const props = withDefaults(
  defineProps<{
    drafts: readonly OfferCreatorDraft[]
    activeDraftId: string
    activeDraftRevision: number
    loading?: boolean
    busy?: boolean
    error?: string
    notice?: string
    disabled?: boolean
    canSave?: boolean
  }>(),
  {
    loading: false,
    busy: false,
    error: '',
    notice: '',
    disabled: false,
    canSave: true,
  },
)

const selectedDraftId = defineModel<string>({ default: '' })

const emit = defineEmits<{
  refresh: []
  load: [draftId: string]
  save: []
  duplicate: []
  discard: []
  clear: []
}>()

const confirmingDiscard = ref(false)

const editingDrafts = computed(() => props.drafts.filter((item) => item.state === 'editing'))
const items = computed<PortalSelectItem[]>(() => [
  selectItem('Gespeicherten Entwurf wählen', ''),
  ...editingDrafts.value.map((item) =>
    selectItem(`${item.title?.trim() || 'Ohne Titel'} (Rev. ${item.revision})`, item.id),
  ),
])
const controlsBusy = computed(() => props.disabled || props.busy || props.loading)

function onSelect(value: unknown) {
  selectedDraftId.value = fromSelectValue(value)
  confirmingDiscard.value = false
}

function onToggle(open: boolean) {
  if (open) emit('refresh')
}

function onConfirmDiscard() {
  confirmingDiscard.value = false
  emit('discard')
}
</script>

<template>
  <PortalDisclosure
    :label="
      activeDraftId
        ? `Angebotsentwurf (Rev. ${activeDraftRevision})`
        : editingDrafts.length
          ? `Gespeicherte Entwürfe (${editingDrafts.length})`
          : 'Gespeicherte Entwürfe'
    "
    content-class="grid gap-3"
    @toggle="onToggle"
  >
    <div class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
      <FieldLabel label="Entwurf auswählen">
        <USelect
          :model-value="toSelectValue(selectedDraftId)"
          :items="items"
          value-key="value"
          label-key="label"
          :disabled="controlsBusy"
          class="w-full"
          @update:model-value="onSelect"
        />
      </FieldLabel>
      <div class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-folder-open"
          class="rounded-full"
          :disabled="!selectedDraftId || controlsBusy"
          @click="emit('load', selectedDraftId)"
        >
          Laden
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          icon="i-lucide-refresh-cw"
          class="rounded-full"
          :loading="loading"
          :disabled="disabled || busy"
          @click="emit('refresh')"
        >
          Aktualisieren
        </UButton>
      </div>
    </div>

    <div v-if="activeDraftId" class="flex flex-wrap items-center gap-2 text-xs text-muted">
      <UBadge color="info" variant="subtle" size="sm">
        Aktiver Entwurf · Rev. {{ activeDraftRevision }}
      </UBadge>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="xs"
        class="rounded-full"
        :disabled="controlsBusy"
        @click="emit('clear')"
      >
        Verknüpfung lösen
      </UButton>
    </div>

    <div class="flex flex-wrap gap-2">
      <UButton
        v-if="canSave"
        type="button"
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-save"
        class="rounded-full"
        :loading="busy"
        :disabled="disabled || loading"
        @click="emit('save')"
      >
        {{ activeDraftId ? 'Entwurf aktualisieren' : 'Als Entwurf speichern' }}
      </UButton>
      <UButton
        v-if="activeDraftId && canSave"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-copy"
        class="rounded-full"
        :disabled="controlsBusy"
        @click="emit('duplicate')"
      >
        Duplizieren
      </UButton>
      <template v-if="activeDraftId && canSave && !confirmingDiscard">
        <UButton
          type="button"
          color="error"
          variant="ghost"
          size="sm"
          icon="i-lucide-trash-2"
          class="rounded-full"
          :disabled="controlsBusy"
          @click="confirmingDiscard = true"
        >
          Verwerfen
        </UButton>
      </template>
      <template v-else-if="activeDraftId && canSave && confirmingDiscard">
        <UButton
          type="button"
          color="error"
          variant="solid"
          size="sm"
          class="rounded-full"
          :loading="busy"
          :disabled="controlsBusy"
          @click="onConfirmDiscard"
        >
          Endgültig verwerfen
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="controlsBusy"
          @click="confirmingDiscard = false"
        >
          Abbrechen
        </UButton>
      </template>
    </div>

    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="warning" variant="subtle" role="status" :description="error" />
  </PortalDisclosure>
</template>
