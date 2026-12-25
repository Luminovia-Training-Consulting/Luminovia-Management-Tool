<script setup lang="ts">
import { computed, ref, watch } from 'vue'

const props = withDefaults(
  defineProps<{
    open?: boolean
    title: string
    description?: string
    confirmLabel?: string
    cancelLabel?: string
    variant?: 'default' | 'destructive'
    busy?: boolean
    confirmPhrase?: string
  }>(),
  {
    open: false,
    confirmLabel: 'Bestätigen',
    cancelLabel: 'Abbrechen',
    variant: 'default',
    busy: false,
  },
)

const emit = defineEmits<{
  'update:open': [value: boolean]
  confirm: []
}>()

const phraseInput = ref('')

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) phraseInput.value = ''
  },
)

const requiresPhrase = computed(() => Boolean(props.confirmPhrase && props.confirmPhrase.length > 0))
const resolvedDescription = computed(
  () =>
    props.description ||
    (requiresPhrase.value
      ? 'Bitte bestätige die Aktion durch Eingabe des Bestätigungsworts.'
      : 'Bitte prüfe die Angaben und bestätige diese Aktion.'),
)
const canConfirm = computed(
  () => !props.busy && (!requiresPhrase.value || phraseInput.value.trim() === (props.confirmPhrase ?? '')),
)

function onUpdateOpen(value: boolean) {
  if (!value && props.busy) return
  emit('update:open', value)
}

function onConfirm() {
  if (!canConfirm.value) return
  emit('confirm')
}
</script>

<template>
  <UModal
    :open="props.open"
    :title="props.title"
    :description="resolvedDescription"
    :dismissible="!props.busy"
    @update:open="onUpdateOpen"
  >
    <template #body>
      <div class="space-y-4">
        <slot />
        <UFormField
          v-if="requiresPhrase"
          :label="`Zur Bestätigung „${props.confirmPhrase}“ eingeben`"
          :ui="{ label: props.variant === 'destructive' ? 'text-danger' : undefined }"
        >
          <UInput
            v-model="phraseInput"
            :disabled="props.busy"
            :placeholder="props.confirmPhrase"
            autocomplete="off"
            class="w-full"
            @keydown.enter.prevent="onConfirm"
          />
        </UFormField>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="props.busy"
          @click="onUpdateOpen(false)"
        >
          {{ props.cancelLabel }}
        </UButton>
        <UButton
          type="button"
          :color="props.variant === 'destructive' ? 'error' : 'primary'"
          variant="solid"
          class="rounded-full"
          :disabled="!canConfirm"
          :aria-busy="props.busy || undefined"
          @click="onConfirm"
        >
          {{ props.confirmLabel }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
