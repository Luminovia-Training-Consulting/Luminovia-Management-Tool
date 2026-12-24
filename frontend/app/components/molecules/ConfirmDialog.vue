<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Label from '~/components/ui/Label.vue'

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
  <Dialog
    :open="props.open"
    :title="props.title"
    :description="props.description"
    @update:open="onUpdateOpen"
  >
    <div class="space-y-4">
      <slot />
      <div v-if="requiresPhrase" class="space-y-2">
        <Label :for="phraseId" :class="props.variant === 'destructive' ? 'text-danger' : ''">
          Zur Bestätigung „{{ props.confirmPhrase }}“ eingeben
        </Label>
        <Input
          :id="phraseId"
          v-model="phraseInput"
          :disabled="props.busy"
          :placeholder="props.confirmPhrase"
          autocomplete="off"
          @keydown.enter.prevent="onConfirm"
        />
      </div>
    </div>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button
          type="button"
          variant="outline"
          shape="pill"
          :disabled="props.busy"
          @click="onUpdateOpen(false)"
        >
          {{ props.cancelLabel }}
        </Button>
        <Button
          type="button"
          :variant="props.variant === 'destructive' ? 'destructive' : 'default'"
          shape="pill"
          :disabled="!canConfirm"
          :aria-busy="props.busy || undefined"
          @click="onConfirm"
        >
          {{ props.confirmLabel }}
        </Button>
      </div>
    </template>
  </Dialog>
</template>
