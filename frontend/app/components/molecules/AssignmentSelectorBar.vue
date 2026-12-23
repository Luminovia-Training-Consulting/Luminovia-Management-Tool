<script setup lang="ts">
import type { Projection } from '~/lib/course-assignments'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'

defineProps<{
  assignments: Projection['assignments']
  selected: string
  creating: boolean
  canManage: boolean
  disabled: boolean
}>()

defineEmits<{
  choose: [value: string | undefined]
  create: []
}>()
</script>

<template>
  <div class="flex flex-wrap items-end gap-2">
    <label v-if="assignments.length" class="grid min-w-0 flex-1 gap-1">
      Aufgabe auswählen
      <Select
        :model-value="creating ? '' : selected"
        :disabled="disabled"
        @update:model-value="$emit('choose', $event)"
      >
        <option value="">Aufgabe auswählen</option>
        <option v-for="item in assignments" :key="item.id" :value="item.id">
          {{ item.title }} · {{ item.published_version ? `v${item.published_version}` : 'Entwurf' }}
        </option>
      </Select>
    </label>
    <Button v-if="canManage" variant="secondary" :disabled="disabled" @click="$emit('create')"
      >Neue Aufgabe</Button
    >
  </div>

  <p v-if="!assignments.length && !creating" class="text-muted-foreground">
    Es sind keine Aufgaben verfügbar.
    {{ canManage ? 'Mit „Neue Aufgabe“ legst du die erste Aufgabe an.' : '' }}
    <NuxtLink to="/help" class="font-medium text-primary underline underline-offset-4"
      >Mehr dazu in der Dokumentation</NuxtLink
    >
  </p>
</template>
