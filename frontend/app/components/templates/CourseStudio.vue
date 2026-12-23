<script setup lang="ts">
import { BookOpen } from 'lucide-vue-next'
import Disclosure from '~/components/ui/Disclosure.vue'
import Card from '~/components/ui/Card.vue'
import { defineAsyncComponent, ref } from 'vue'
import { useRoute } from '#app'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readStudio, changeStudio, type StudioChange } from '~/lib/course-studio'
import type { CourseWorkspace } from '~/lib/course-workspace'
import CourseLessons from '~/components/organisms/CourseLessons.vue'
const CourseStudioEditor = defineAsyncComponent(() => import('~/components/organisms/CourseStudioEditor.vue'))
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ room: CourseWorkspace; disabled: boolean }>()
defineEmits<{ download: [id: string] }>()
const route = useRoute()
const open = ref(Boolean(props.room.access.learner && route.path === '/lms'))
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => (open.value ? props.room.id : ''),
  (ctx) => readStudio(ctx, props.room),
)
function change(action: StudioChange) {
  void save((ctx, data) => changeStudio(ctx, props.room, data, action))
}
</script>
<template>
  <Card id="course-curriculum" accent="blue" class="grid min-w-0 gap-3 rounded-2xl p-4 wrap-anywhere">
    <Button
      variant="outline"
      shape="pill"
      class="justify-self-start"
      :aria-expanded="open"
      :disabled="busy || disabled"
      @click="open = !open"
      ><BookOpen class="size-4" aria-hidden="true" />{{
        open ? 'Lehrplan schließen' : 'Lehrplan öffnen'
      }}</Button
    >
    <template v-if="open">
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" @retry="reload" />
      <fieldset v-else class="grid min-w-0 gap-3" :disabled="disabled || busy || !!warning">
        <h3 class="font-display font-semibold">Lehrplan · Version {{ value.published_version }}</h3>
        <CourseLessons
          :data="value.published_content"
          :files="room.resources"
          :busy="busy || disabled"
          @download="$emit('download', $event)"
        />
        <Disclosure
          v-if="value.can_edit && room.writable && room.access.staff"
          trigger-class="font-semibold"
          label="Lehrplan bearbeiten"
        >
          <CourseStudioEditor :room="room" :data="value" @change="change" />
        </Disclosure></fieldset
    ></template>
  </Card>
</template>
