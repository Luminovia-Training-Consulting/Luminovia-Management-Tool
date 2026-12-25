<script lang="ts">
import { z } from 'zod'

export const profileCourseSchema = z.object({
  course_run_id: z.uuid(),
  title: z.string(),
  time_zone: z.string(),
  starts_at: z.iso.datetime({ offset: true }),
  ends_at: z.iso.datetime({ offset: true }),
  state: z.enum(['past', 'current', 'upcoming']),
  can_open: z.boolean(),
  topic_ids: z.array(z.string()).default([]),
})

export type ProfileCourse = z.infer<typeof profileCourseSchema>

export const profileCourseStatusMeta: Record<
  ProfileCourse['state'],
  { label: string; color: 'success' | 'info' | 'neutral' }
> = {
  current: { label: 'Laufend', color: 'success' },
  upcoming: { label: 'Bevorstehend', color: 'info' },
  past: { label: 'Abgeschlossen', color: 'neutral' },
}

export function profileCourseHref(courseRunId: string): string {
  return `/courses?run=${encodeURIComponent(courseRunId)}&view=course`
}
</script>
<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { PeopleContext } from '~/lib/people-details'
import { scopedRpc } from '~/lib/scoped-rpc'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  ctx: PeopleContext
  userId: string
}>()

const loading = ref(false)
const loadError = ref(false)
const courses = shallowRef<ProfileCourse[]>()
let controller: AbortController | undefined

function formatRange(course: ProfileCourse): string {
  try {
    return `${formatDateTimeDe(course.starts_at, course.time_zone)} – ${formatDateTimeDe(course.ends_at, course.time_zone)}`
  } catch {
    return `${formatDateTimeDe(course.starts_at)} – ${formatDateTimeDe(course.ends_at)}`
  }
}

async function load() {
  controller?.abort()
  const active = new AbortController()
  controller = active
  const onParentAbort = () => active.abort(props.ctx.signal.reason)
  if (props.ctx.signal.aborted) {
    active.abort(props.ctx.signal.reason)
    return
  }
  props.ctx.signal.addEventListener('abort', onParentAbort, { once: true })
  loading.value = true
  loadError.value = false
  courses.value = undefined
  try {
    const raw = await scopedRpc({ ...props.ctx, signal: active.signal }, 'profile_courses', {
      p_user_id: props.userId,
    })
    if (active.signal.aborted) return
    courses.value = z.array(profileCourseSchema).parse(raw)
  } catch {
    if (!active.signal.aborted) {
      courses.value = undefined
      loadError.value = true
    }
  } finally {
    props.ctx.signal.removeEventListener('abort', onParentAbort)
    if (controller === active && !active.signal.aborted) loading.value = false
  }
}

watch(
  [() => props.ctx, () => props.userId],
  (_, __, onCleanup) => {
    void load()
    onCleanup(() => controller?.abort())
  },
  { immediate: true },
)
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'peach' })" aria-label="Zugewiesene Kurse">
    <template #header>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-book-open" class="size-4 text-tone" aria-hidden="true" />
          <h3 class="font-display font-semibold">Zugewiesene Kurse</h3>
        </div>
        <UBadge v-if="courses?.length" color="neutral" variant="subtle" class="tabular-nums">
          {{ courses.length }}
        </UBadge>
      </div>
    </template>
    <AsyncState v-if="loading" state="loading" variant="rows" :count="2" />
    <div v-else-if="loadError" class="grid gap-3">
      <UAlert color="error" variant="subtle" role="alert" description="Kurse konnten nicht geladen werden." />
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-refresh-cw"
        class="justify-self-start"
        @click="load"
      >
        Erneut laden
      </UButton>
    </div>
    <p v-else-if="!courses?.length" class="text-sm text-muted">Keine zugewiesenen Kurse sichtbar.</p>
    <ul v-else class="divide-y divide-hairline text-sm">
      <li
        v-for="course in courses"
        :key="course.course_run_id"
        class="flex flex-wrap items-start justify-between gap-3 py-3 first:pt-0 last:pb-0"
      >
        <div class="grid min-w-0 gap-1">
          <UButton
            v-if="course.can_open"
            :to="profileCourseHref(course.course_run_id)"
            variant="link"
            color="primary"
            trailing-icon="i-lucide-arrow-up-right"
            class="justify-start p-0 font-semibold wrap-anywhere"
          >
            {{ course.title }}
          </UButton>
          <span v-else class="font-semibold wrap-anywhere">{{ course.title }}</span>
          <span class="text-xs text-muted"> {{ formatRange(course) }} · {{ course.time_zone }} </span>
        </div>
        <UBadge :color="profileCourseStatusMeta[course.state].color" variant="subtle" class="shrink-0">
          {{ profileCourseStatusMeta[course.state].label }}
        </UBadge>
      </li>
    </ul>
  </UCard>
</template>
