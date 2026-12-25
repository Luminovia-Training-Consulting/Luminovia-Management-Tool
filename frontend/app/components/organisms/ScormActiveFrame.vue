<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { RuntimeScormArchive } from '~/composables/courses/useCourseScormMaterials'
import {
  scormCommitPayloadSchema,
  scormTotalTime,
  type CourseScormPackage,
  type ScormCommitPayload,
  type ScormRuntimeState,
} from '~/lib/scorm-course'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  summary: CourseScormPackage
  archive: RuntimeScormArchive | null
  archiveError: boolean
  lessonId: string
  launchId: string
  runtimeUrl: URL | null
  runtimeState: ScormRuntimeState | null
  runtimeError: boolean
  saving: boolean
  saved: boolean
}>()

const emit = defineEmits<{
  selectLesson: [lessonId: string]
  commit: [cmi: ScormCommitPayload]
  frameError: []
}>()

const frame = ref<HTMLIFrameElement | null>(null)
const assetFormat = ref<'blob' | 'bytes' | null>(null)
const frameStatus = ref<'loading' | 'playing' | 'error'>('loading')
let readyTimer: ReturnType<typeof setTimeout> | undefined
let sentLaunch = false

const lessonItems = computed<PortalSelectItem[]>(() =>
  props.summary.lessons.map((lesson) => selectItem(lesson.title, lesson.id)),
)
const activeLesson = computed(() => props.summary.lessons.find((lesson) => lesson.id === props.lessonId))
const launchPath = computed(
  () => props.archive?.launches.find((launch) => launch.id === props.lessonId)?.path,
)

function clearTimer() {
  if (readyTimer !== undefined) {
    clearTimeout(readyTimer)
    readyTimer = undefined
  }
}

function sendHello() {
  if (!props.runtimeUrl) return
  frame.value?.contentWindow?.postMessage(
    { type: 'scorm:hello', launch: props.launchId },
    props.runtimeUrl.origin,
  )
}

async function transferAssets() {
  const runtime = props.runtimeUrl
  const state = props.runtimeState
  const archive = props.archive
  const path = launchPath.value
  const format = assetFormat.value
  const receiver = frame.value?.contentWindow
  if (!runtime || !state || !archive || !path || !format || !receiver || sentLaunch) return
  sentLaunch = true
  try {
    const transferable: ArrayBuffer[] = []
    const assets =
      format === 'blob'
        ? [...archive.files]
        : await Promise.all(
            [...archive.files].map(async ([name, blob]) => {
              const buffer = await blob.arrayBuffer()
              transferable.push(buffer)
              return [name, new Uint8Array(buffer)] as const
            }),
          )
    receiver.postMessage(
      {
        type: 'scorm:launch',
        launch: props.launchId,
        files: assets,
        path,
        cmi: state.cmi,
        title: activeLesson.value?.title ?? props.summary.title,
        adapter: {
          studentId: state.student_id,
          studentName: 'Learner',
          preview: !state.can_write,
          totalTime: scormTotalTime(state.total_elapsed_cs),
          hasPreviousState: state.revision > 0,
          launchData: '',
          masteryScore: null,
        },
      },
      runtime.origin,
      transferable,
    )
    frameStatus.value = 'playing'
  } catch {
    frameStatus.value = 'error'
    emit('frameError')
  }
}

function handleMessage(event: MessageEvent) {
  const runtime = props.runtimeUrl
  if (
    !runtime ||
    event.origin !== runtime.origin ||
    event.source !== frame.value?.contentWindow ||
    !event.data ||
    typeof event.data !== 'object'
  ) {
    return
  }
  const data = event.data as Record<string, unknown>
  if (data.launch !== props.launchId) return
  if (data.type === 'scorm:ready') {
    clearTimer()
    assetFormat.value = assetFormat.value ?? (data.assetFormat === 'blob' ? 'blob' : 'bytes')
    return
  }
  if (data.type === 'scorm:error') {
    clearTimer()
    frameStatus.value = 'error'
    emit('frameError')
    return
  }
  if (data.type === 'scorm:commit' && props.runtimeState?.can_write) {
    const parsed = scormCommitPayloadSchema.safeParse(data.cmi)
    if (parsed.success) emit('commit', parsed.data)
  }
}

watch(
  () => props.launchId,
  () => {
    clearTimer()
    sentLaunch = false
    assetFormat.value = null
    frameStatus.value = 'loading'
    if (props.runtimeUrl) {
      readyTimer = setTimeout(() => {
        frameStatus.value = 'error'
        emit('frameError')
      }, 12_000)
    }
  },
  { immediate: true },
)

watch([assetFormat, () => props.runtimeState, () => props.archive, launchPath], () => {
  void transferAssets()
})

onMounted(() => {
  window.addEventListener('message', handleMessage)
})

onBeforeUnmount(() => {
  clearTimer()
  window.removeEventListener('message', handleMessage)
})

const hasError = computed(
  () =>
    props.archiveError ||
    props.runtimeError ||
    Boolean(props.archive && !launchPath.value) ||
    frameStatus.value === 'error',
)
</script>

<template>
  <div class="grid min-w-0 gap-3">
    <UFormField label="Lektion wählen">
      <USelect
        :model-value="lessonId"
        :items="lessonItems"
        value-key="value"
        label-key="label"
        :disabled="saving"
        class="w-full"
        @update:model-value="emit('selectLesson', fromSelectValue($event))"
      />
    </UFormField>

    <UAlert
      v-if="!runtimeUrl"
      color="error"
      variant="subtle"
      role="alert"
      description="Die isolierte SCORM-Laufzeitumgebung ist nicht konfiguriert."
    />
    <template v-else>
      <UAlert
        v-if="hasError"
        color="error"
        variant="subtle"
        role="alert"
        description="Die SCORM-Lektion konnte nicht geladen oder gespeichert werden."
      />
      <AsyncState v-else-if="frameStatus === 'loading'" state="loading" variant="detail" :count="2" />
      <UAlert
        v-if="saving"
        color="info"
        variant="subtle"
        role="status"
        description="Fortschritt wird gespeichert …"
      />
      <UAlert
        v-else-if="saved"
        color="success"
        variant="subtle"
        role="status"
        description="Fortschritt gespeichert."
      />
      <div
        v-if="!hasError"
        :key="launchId"
        class="w-full overflow-hidden rounded-xl border border-default bg-default"
      >
        <iframe
          ref="frame"
          :title="activeLesson?.title ?? summary.title"
          :src="runtimeUrl.href"
          sandbox="allow-scripts allow-same-origin"
          referrerpolicy="no-referrer"
          class="h-[34rem] w-full border-0"
          @load="sendHello"
        />
      </div>
    </template>
  </div>
</template>
