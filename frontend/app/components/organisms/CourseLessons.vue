<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { lessonText, type Curriculum } from '~/lib/course-studio'
import type { CourseResource } from '~/lib/course-workspace'
import { downloadable } from '~/lib/course-workspace'
import { fromSelectValue, selectItem } from '~/lib/select-items'
import { readStorageJson, writeStorageJson } from '~/lib/storage'
defineEmits<{ download: [id: string] }>()
const props = defineProps<{
  data: Curriculum
  files: CourseResource[]
  busy: boolean
  storageKey?: string
}>()
const modules = computed(() => props.data.modules.filter((row) => !row.archived))
const moduleItems = computed(() => modules.value.map((row) => selectItem(row.title, row.id)))
const selected = ref('')
const active = computed(() => modules.value.find((row) => row.id === selected.value) ?? modules.value[0])
const lessons = computed(() => active.value?.lessons.filter((lesson) => !lesson.archived) ?? [])
const resolvedStorageKey = computed(() => {
  if (props.storageKey) return `luminovia.lesson-checklist:${props.storageKey}`
  const anchor = modules.value[0]?.id ?? 'default'
  return `luminovia.lesson-checklist:${anchor}`
})
const checked = ref<Record<string, boolean>>({})
watch(
  resolvedStorageKey,
  (key) => {
    const stored = readStorageJson<Record<string, unknown>>(key)
    const clean: Record<string, boolean> = {}
    if (stored && typeof stored === 'object') {
      for (const [entryKey, value] of Object.entries(stored)) {
        if (typeof value === 'boolean') clean[entryKey] = value
      }
    }
    checked.value = clean
  },
  { immediate: true },
)
watch(
  checked,
  (next) => {
    writeStorageJson(resolvedStorageKey.value, next)
  },
  { deep: true },
)
</script>
<template>
  <p v-if="!active">Noch keine Module veröffentlicht.</p>
  <template v-else>
    <label v-if="modules.length > 1" class="grid gap-1 text-sm">
      <span class="font-medium">Modul</span>
      <USelect
        :model-value="active.id"
        :items="moduleItems"
        class="w-full"
        @update:model-value="selected = fromSelectValue($event)"
      />
    </label>
    <h4 v-else class="font-semibold">{{ active.title }}</h4>
    <p class="whitespace-pre-wrap">{{ active.description }}</p>
    <PortalDisclosure v-for="lesson in lessons" :key="lesson.id" class="min-w-0" trigger-class="font-medium">
      <template #summary>{{ lesson.title }} · {{ lesson.duration_minutes }} Min.</template>
      <div class="mt-3 grid gap-2">
        <p class="whitespace-pre-wrap text-muted-foreground">{{ lesson.objectives }}</p>
        <p class="whitespace-pre-wrap">{{ lessonText(lesson.body) }}</p>
        <div
          v-for="block in lesson.blocks"
          :key="block.id"
          class="rounded-md border bg-muted p-3 whitespace-pre-wrap"
        >
          <p class="font-medium">{{ block.title }}</p>
          <UCheckbox
            v-if="block.kind === 'checklist'"
            :model-value="Boolean(checked[lesson.id + block.id])"
            :label="block.text"
            @update:model-value="checked[lesson.id + block.id] = $event === true"
          />
          <p v-else>{{ block.text }}</p>
          <PortalDisclosure v-if="block.kind === 'practice' && block.answer" label="Lösung anzeigen">
            {{ block.answer }}
          </PortalDisclosure>
        </div>
        <UButton
          v-for="file in files.filter((item) => lesson.material_ids?.includes(item.id) && downloadable(item))"
          :key="file.id"
          color="neutral"
          variant="outline"
          class="justify-self-start"
          :disabled="busy"
          @click="$emit('download', file.id)"
          >{{ file.name }}</UButton
        >
      </div>
    </PortalDisclosure>
  </template>
</template>
