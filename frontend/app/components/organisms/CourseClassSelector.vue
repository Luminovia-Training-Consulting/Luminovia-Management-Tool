<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'

defineProps<{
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
</script>

<template>
  <Button v-if="!pickClasses" variant="outline" @click="emit('open')">Klassen zuordnen</Button>
  <AsyncState v-else-if="!options" :state="status" @retry="emit('reload')" />
  <p v-else-if="!options.length">Keine Klassen für diese Firma verfügbar.</p>
  <template v-else>
    <label v-for="i in count" :key="i">
      Klasse für Durchführung {{ i }}
      <Select
        :model-value="classes[i - 1] ?? ''"
        @update:model-value="emit('updateClass', i - 1, $event ?? '')"
      >
        <option value="">Ohne Klasse</option>
        <option v-for="row in options" :key="row.id" :value="row.id">{{ row.name }}</option>
      </Select>
    </label>
  </template>
</template>
