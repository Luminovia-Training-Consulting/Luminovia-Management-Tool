<script setup lang="ts">
import { computed, ref } from 'vue'
import { lessonText, type Curriculum } from '~/lib/course-studio'
import type { CourseResource } from '~/lib/course-workspace'
import { downloadable } from '~/lib/course-workspace'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
defineEmits<{ download: [id: string] }>()
const props = defineProps<{ data: Curriculum; files: CourseResource[]; busy: boolean }>()
const modules = computed(() => props.data.modules.filter((row) => !row.archived))
const selected = ref('')
const active = computed(() => modules.value.find((row) => row.id === selected.value) ?? modules.value[0])
const lessons = computed(() => active.value?.lessons.filter((lesson) => !lesson.archived) ?? [])
const checked = ref<Record<string, boolean>>({})
</script>
<template>
  <p v-if="!active">Noch keine Module veröffentlicht.</p>
  <template v-else>
    <label v-if="modules.length > 1"
      >Modul<Select :model-value="active.id" @update:model-value="selected = $event ?? ''"
        ><option v-for="row in modules" :key="row.id" :value="row.id">{{ row.title }}</option></Select
      ></label
    >
    <h4 v-else class="font-semibold">{{ active.title }}</h4>
    <p class="whitespace-pre-wrap">{{ active.description }}</p>
    <details v-for="lesson in lessons" :key="lesson.id" class="min-w-0 border-t pt-3">
      <summary class="cursor-pointer font-medium">
        {{ lesson.title }} · {{ lesson.duration_minutes }} Min.
      </summary>
      <div class="mt-3 grid gap-2">
        <p class="whitespace-pre-wrap text-muted-foreground">{{ lesson.objectives }}</p>
        <p class="whitespace-pre-wrap">{{ lessonText(lesson.body) }}</p>
        <div
          v-for="block in lesson.blocks"
          :key="block.id"
          class="rounded-md border bg-muted p-3 whitespace-pre-wrap"
        >
          <p class="font-medium">{{ block.title }}</p>
          <Checkbox v-if="block.kind === 'checklist'" v-model="checked[lesson.id + block.id]">{{
            block.text
          }}</Checkbox>
          <p v-else>{{ block.text }}</p>
          <details v-if="block.kind === 'practice' && block.answer">
            <summary>Lösung anzeigen</summary>
            {{ block.answer }}
          </details>
        </div>
        <Button
          v-for="file in files.filter((item) => lesson.material_ids?.includes(item.id) && downloadable(item))"
          :key="file.id"
          variant="outline"
          :disabled="busy"
          @click="$emit('download', file.id)"
          >{{ file.name }}</Button
        >
      </div>
    </details>
  </template>
</template>
