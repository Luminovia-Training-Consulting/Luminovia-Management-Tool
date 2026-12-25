<script setup lang="ts">
import { toRaw } from 'vue'
import { criterion, type Task } from '~/lib/course-assignments'
const rows = defineModel<Task['rubric']>({ required: true })
const rowKeys = new WeakMap<object, number>()
let nextRowKey = 1
function rowKey(item: object): number {
  const raw = toRaw(item)
  let key = rowKeys.get(raw)
  if (key === undefined) {
    key = nextRowKey++
    rowKeys.set(raw, key)
  }
  return key
}
</script>
<template>
  <div class="grid gap-3">
    <fieldset v-for="(row, i) in rows" :key="rowKey(row)" class="grid min-w-0 gap-2 rounded-lg border p-3">
      <legend>Kriterium {{ i + 1 }}</legend>
      <UFormField label="Bezeichnung" required>
        <UInput v-model="row.label" required maxlength="160" class="w-full" />
      </UFormField>
      <div
        v-for="(level, n) in row.levels"
        :key="rowKey(level)"
        class="grid grid-cols-[minmax(0,1fr)_5rem] gap-1"
      >
        <UFormField :label="`Stufe ${n + 1}`" required>
          <UInput v-model="level.label" required maxlength="160" class="w-full" />
        </UFormField>
        <UFormField label="Punkte" required>
          <UInput
            type="number"
            :model-value="String(level.points)"
            :readonly="n === 0"
            min="0"
            max="1000"
            required
            class="w-full"
            @update:model-value="level.points = Number($event)"
          />
        </UFormField>
      </div>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="row.levels.length < 8"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          @click="row.levels.push({ label: '', points: (row.levels.at(-1)?.points ?? 0) + 1 })"
          >Stufe ergänzen</UButton
        >
        <UButton
          v-if="row.levels.length > 2"
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          @click="row.levels.pop()"
          >Letzte Stufe entfernen</UButton
        >
        <UButton
          v-if="rows.length > 1"
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          @click="rows.splice(i, 1)"
          >Kriterium entfernen</UButton
        >
      </div>
    </fieldset>
    <UButton
      v-if="rows.length < 20"
      type="button"
      color="neutral"
      variant="outline"
      @click="rows.push(criterion())"
      >Kriterium ergänzen</UButton
    >
  </div>
</template>
