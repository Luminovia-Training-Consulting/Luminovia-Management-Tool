<script setup lang="ts">
import { computed } from 'vue'
import type { Projection } from '~/lib/course-assignments'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

const props = defineProps<{
  assignments: Projection['assignments']
  selected: string
  creating: boolean
  canManage: boolean
  disabled: boolean
}>()

const emit = defineEmits<{
  choose: [value: string | undefined]
  create: []
}>()

const assignmentItems = computed(() => [
  selectItem('Aufgabe auswählen', ''),
  ...props.assignments.map((item) =>
    selectItem(
      `${item.title} · ${item.published_version ? `v${item.published_version}` : 'Entwurf'}`,
      item.id,
    ),
  ),
])

function onChoose(value: unknown) {
  emit('choose', fromSelectValue(value))
}
</script>

<template>
  <div class="flex flex-wrap items-end gap-2">
    <label v-if="assignments.length" class="grid min-w-0 flex-1 gap-1">
      Aufgabe auswählen
      <USelect
        :model-value="toSelectValue(creating ? '' : selected)"
        :items="assignmentItems"
        value-key="value"
        label-key="label"
        :disabled="disabled"
        class="w-full"
        @update:model-value="onChoose"
      />
    </label>
    <UButton v-if="canManage" color="neutral" variant="soft" :disabled="disabled" @click="$emit('create')"
      >Neue Aufgabe</UButton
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
