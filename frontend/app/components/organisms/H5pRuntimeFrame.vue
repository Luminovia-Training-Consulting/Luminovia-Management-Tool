<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { H5pLaunchState } from '~/composables/courses/useCourseH5pPlayback'
import type { H5pProgress } from '~/lib/h5p-playback'

const props = defineProps<{
  launch: H5pLaunchState
  canComplete: boolean
}>()

const emit = defineEmits<{
  progress: [result: H5pProgress]
  close: []
}>()

const frame = ref<HTMLIFrameElement | null>(null)
const failed = ref(false)
const active = ref(false)
let transferred = false
let timeoutId: ReturnType<typeof setTimeout> | undefined

function clearTimer() {
  if (timeoutId !== undefined) {
    clearTimeout(timeoutId)
    timeoutId = undefined
  }
}

function handleMessage(event: MessageEvent) {
  const target = frame.value?.contentWindow
  if (
    !target ||
    event.origin !== props.launch.origin ||
    event.source !== target ||
    !event.data ||
    typeof event.data !== 'object'
  ) {
    return
  }
  const data = event.data as Record<string, unknown>
  if (data.session !== props.launch.sessionId) return
  if (data.type === 'h5p-ready' && !transferred) {
    try {
      target.postMessage(
        { type: 'h5p-open', session: props.launch.sessionId, files: props.launch.assets },
        props.launch.origin,
        props.launch.assets.map(({ bytes }) => bytes),
      )
      transferred = true
    } catch {
      clearTimer()
      failed.value = true
    }
    return
  }
  if (data.type === 'h5p-error' || data.type === 'h5p-started') {
    clearTimer()
    failed.value = data.type === 'h5p-error'
    active.value = data.type === 'h5p-started'
    return
  }
  if (
    props.canComplete &&
    data.type === 'h5p-progress' &&
    transferred &&
    typeof data.completed === 'boolean' &&
    (data.score === null ||
      (typeof data.score === 'number' &&
        Number.isFinite(data.score) &&
        data.score >= 0 &&
        data.score <= 1)) &&
    (data.completed || data.score !== null)
  ) {
    emit('progress', {
      completed: data.completed,
      score: data.score as number | null,
    })
  }
}

function startTimer() {
  clearTimer()
  transferred = false
  failed.value = false
  active.value = false
  timeoutId = setTimeout(() => {
    failed.value = true
  }, 30_000)
}

watch(() => props.launch.sessionId, startTimer, { immediate: true })

onMounted(() => {
  window.addEventListener('message', handleMessage)
})

onBeforeUnmount(() => {
  clearTimer()
  window.removeEventListener('message', handleMessage)
})
</script>

<template>
  <div class="grid min-w-0 gap-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p class="truncate font-medium text-default">{{ launch.title }}</p>
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-x"
        class="rounded-full"
        @click="emit('close')"
      >
        Schließen
      </UButton>
    </div>
    <UAlert
      v-if="failed"
      color="error"
      variant="subtle"
      role="alert"
      description="Die H5P-Aktivität konnte in der Laufzeitumgebung nicht gestartet werden."
    />
    <template v-else>
      <AsyncState v-if="!active" state="loading" variant="detail" :count="2" />
      <div class="w-full overflow-hidden rounded-xl border border-default bg-default">
        <iframe
          ref="frame"
          :src="launch.url"
          :title="launch.title"
          sandbox="allow-scripts allow-same-origin"
          referrerpolicy="no-referrer"
          class="h-[34rem] w-full border-0"
        />
      </div>
    </template>
  </div>
</template>
