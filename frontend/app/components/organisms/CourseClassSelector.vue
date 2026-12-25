<script setup lang="ts">
import { computed } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  pickClasses: boolean
  count: number
  classes: string[]
  options?: { id: string; name: string }[]
  status: 'loading' | 'unavailable' | 'denied' | 'empty'
}>()

const emit = defineEmits<{
  open: []
  reload: []
  updateClass: [index: number, value: string]
}>()

const classItems = computed<PortalSelectItem[]>(() => [
  selectItem('Ohne Klasse', ''),
  ...(props.options ?? []).map((row) => selectItem(row.name, row.id)),
])
</script>

<template>
  <UButton v-if="!pickClasses" type="button" color="neutral" variant="outline" @click="emit('open')"
    >Klassen zuordnen</UButton
  >
  <AsyncState v-else-if="!options" :state="status" @retry="emit('reload')" />
  <p v-else-if="!options.length">Keine Klassen für diese Firma verfügbar.</p>
  <template v-else>
    <label v-for="i in count" :key="i">
      Klasse für Durchführung {{ i }}
      <USelect
        :model-value="toSelectValue(classes[i - 1])"
        :items="classItems"
        value-key="value"
        label-key="label"
        class="w-full"
        @update:model-value="emit('updateClass', i - 1, fromSelectValue($event))"
      />
    </label>
  </template>
</template>
