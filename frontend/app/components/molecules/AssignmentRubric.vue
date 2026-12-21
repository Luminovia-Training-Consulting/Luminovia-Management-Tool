<script setup lang="ts">
import { criterion, type Task } from '~/lib/course-assignments'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
const rows = defineModel<Task['rubric']>({ required: true })
</script>
<template>
  <div class="grid gap-3">
    <fieldset v-for="(row, i) in rows" :key="i" class="grid min-w-0 gap-2 rounded-lg border p-3">
      <legend>Kriterium {{ i + 1 }}</legend>
      <label>Bezeichnung<Input v-model="row.label" required maxlength="160" /></label>
      <div v-for="(level, n) in row.levels" :key="n" class="grid grid-cols-[minmax(0,1fr)_5rem] gap-1">
        <label>Stufe {{ n + 1 }}<Input v-model="level.label" required maxlength="160" /></label>
        <label
          >Punkte<Input
            type="number"
            :model-value="String(level.points)"
            :readonly="n === 0"
            min="0"
            max="1000"
            required
            @update:model-value="level.points = Number($event)"
        /></label>
      </div>
      <div class="flex flex-wrap gap-2">
        <Button
          v-if="row.levels.length < 8"
          size="sm"
          variant="outline"
          @click="row.levels.push({ label: '', points: (row.levels.at(-1)?.points ?? 0) + 1 })"
          >Stufe ergänzen</Button
        >
        <Button v-if="row.levels.length > 2" size="sm" variant="ghost" @click="row.levels.pop()"
          >Letzte Stufe entfernen</Button
        >
        <Button v-if="rows.length > 1" size="sm" variant="ghost" @click="rows.splice(i, 1)"
          >Kriterium entfernen</Button
        >
      </div>
    </fieldset>
    <Button v-if="rows.length < 20" variant="outline" @click="rows.push(criterion())"
      >Kriterium ergänzen</Button
    >
  </div>
</template>
