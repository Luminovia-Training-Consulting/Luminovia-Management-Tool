<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'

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

const phraseId = useId()
const phraseInput = ref('')

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) phraseInput.value = ''
  },
)

const requiresPhrase = computed(() => Boolean(props.confirmPhrase && props.confirmPhrase.length > 0))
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
    :description="props.description"
    :dismissible="!props.busy"
    @update:open="onUpdateOpen"
  >
    <template #body>
      <div class="space-y-4">
        <slot />
        <div v-if="requiresPhrase" class="space-y-2">
          <label
            :for="phraseId"
            class="block text-sm font-medium leading-none"
            :class="props.variant === 'destructive' ? 'text-danger' : ''"
          >
            Zur Bestätigung „{{ props.confirmPhrase }}“ eingeben
          </label>
          <UInput
            :id="phraseId"
            v-model="phraseInput"
            :disabled="props.busy"
            :placeholder="props.confirmPhrase"
            autocomplete="off"
            class="w-full"
            @keydown.enter.prevent="onConfirm"
          />
        </div>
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
