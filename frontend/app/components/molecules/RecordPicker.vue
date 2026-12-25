<script setup lang="ts">
import { computed } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
const keyword = defineModel<string>('keyword', { required: true })
const selected = defineModel<string>({ required: true })
const props = defineProps<{
  label: string
  items: readonly { id: string; label: string }[]
  more?: boolean
  disabled?: boolean
  searched?: boolean
  busy?: boolean
}>()
defineEmits<{ search: []; next: [] }>()
const selectItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...props.items.map((item) => selectItem(`${item.label} · ${item.id.slice(0, 8)}`, item.id)),
])
const selectedValue = computed({
  get: () => toSelectValue(selected.value),
  set: (value: string) => {
    selected.value = fromSelectValue(value)
  },
})
</script>
<template>
  <div class="grid min-w-0 gap-2">
    <UForm :state="{ keyword }" :loading-auto="false" class="flex min-w-0 gap-2" @submit="$emit('search')">
      <SearchField
        v-model="keyword"
        :disabled="disabled"
        :label="label + ' suchen'"
        :placeholder="label + ' suchen'"
        class="flex-1"
        maxlength="160"
      />
      <UButton
        size="sm"
        square
        type="submit"
        color="neutral"
        variant="outline"
        icon="i-lucide-search"
        class="min-h-11 size-11"
        aria-label="Suche starten"
        :disabled="disabled || busy"
      />
    </UForm>
    <p v-if="busy" role="status" class="text-sm text-muted">Suche läuft …</p>
    <p v-else-if="searched && !items.length" role="status" class="text-sm text-muted">
      Keine Treffer für diese Suche.
    </p>
    <UFormField v-if="items.length" :label="label" class="min-w-0">
      <USelect
        v-model="selectedValue"
        :items="selectItems"
        class="w-full min-w-0 truncate"
        :disabled="disabled"
      />
    </UFormField>
    <InfiniteSentinel v-if="more" @visible="!disabled && !busy && $emit('next')" />
  </div>
</template>
