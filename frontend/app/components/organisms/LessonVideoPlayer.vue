<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import {
  AUTO_COMPLETE_WATCH_PERCENT,
  evaluateLessonProgress,
  validateSafeVideoUrl,
  type LessonProgressSummary,
} from '~/lib/lms-advanced'

const props = withDefaults(
  defineProps<{
    courseRunId: string
    lessonId: string
    src: string
    title?: string
    initialPositionSecs?: number
    durationSecs?: number
    completed?: boolean
    syncDebounceMs?: number
    saving?: boolean
    syncError?: string
  }>(),
  {
    title: 'Lektionsvideo',
    initialPositionSecs: 0,
    durationSecs: 0,
    completed: false,
    syncDebounceMs: 5000,
    saving: false,
    syncError: '',
  },
)

const emit = defineEmits<{
  progress: [summary: LessonProgressSummary]
  completed: [summary: LessonProgressSummary]
}>()

const videoRef = ref<HTMLVideoElement | null>(null)
const currentSecs = ref(Math.max(0, props.initialPositionSecs))
const totalSecs = ref(Math.max(0, props.durationSecs))
const playbackRate = ref(100)
const markedCompleted = ref(props.completed)
const mediaError = ref(false)
let syncTimer: ReturnType<typeof setTimeout> | undefined
let completionEmitted = props.completed

const safeSrc = computed(() => validateSafeVideoUrl(props.src))

const summary = computed<LessonProgressSummary>(() =>
  evaluateLessonProgress({
    course_run_id: props.courseRunId,
    lesson_id: props.lessonId,
    position_secs: currentSecs.value,
    duration_secs: totalSecs.value,
    completed: markedCompleted.value,
    playback_rate_hundredths: playbackRate.value,
  }),
)

function clearSyncTimer() {
  if (syncTimer !== undefined) {
    clearTimeout(syncTimer)
    syncTimer = undefined
  }
}

function flushSync() {
  clearSyncTimer()
  const current = summary.value
  emit('progress', current)
  if (current.auto_completed && !completionEmitted) {
    completionEmitted = true
    markedCompleted.value = true
    emit('completed', current)
  }
}

function scheduleSync() {
  if (syncTimer !== undefined) return
  syncTimer = setTimeout(flushSync, Math.max(250, props.syncDebounceMs))
}

function formatClock(secs: number): string {
  const safe = Math.max(0, Math.floor(Number.isFinite(secs) ? secs : 0))
  const hours = Math.floor(safe / 3600)
  const minutes = Math.floor((safe % 3600) / 60)
  const rem = safe % 60
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, '0')}:${String(rem).padStart(2, '0')}`
  }
  return `${minutes}:${String(rem).padStart(2, '0')}`
}

function onLoadedMetadata() {
  const el = videoRef.value
  if (!el) return
  if (Number.isFinite(el.duration) && el.duration > 0) {
    totalSecs.value = Math.floor(el.duration)
  }
  const resumeAt = Math.max(0, props.initialPositionSecs)
  if (resumeAt > 0 && (totalSecs.value === 0 || resumeAt < totalSecs.value)) {
    el.currentTime = resumeAt
    currentSecs.value = Math.floor(resumeAt)
  }
  playbackRate.value = Math.round((el.playbackRate || 1) * 100)
  mediaError.value = false
}

function onTimeUpdate() {
  const el = videoRef.value
  if (!el) return
  currentSecs.value = Math.floor(Math.max(0, el.currentTime || 0))
  if (Number.isFinite(el.duration) && el.duration > 0) {
    totalSecs.value = Math.floor(el.duration)
  }
  if (summary.value.auto_completed && !completionEmitted) {
    flushSync()
    return
  }
  scheduleSync()
}

function onRateChange() {
  const el = videoRef.value
  if (!el) return
  playbackRate.value = Math.round((el.playbackRate || 1) * 100)
  scheduleSync()
}

function onEnded() {
  if (totalSecs.value > 0) currentSecs.value = totalSecs.value
  markedCompleted.value = true
  flushSync()
}

watch(
  () => [props.courseRunId, props.lessonId, props.src],
  () => {
    clearSyncTimer()
    currentSecs.value = Math.max(0, props.initialPositionSecs)
    totalSecs.value = Math.max(0, props.durationSecs)
    markedCompleted.value = props.completed
    completionEmitted = props.completed
    mediaError.value = false
  },
)

onScopeDispose(clearSyncTimer)
</script>
<template>
  <div class="grid min-w-0 gap-3 rounded-xl border border-default bg-elevated p-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <UIcon name="i-lucide-play-circle" class="size-4 shrink-0 text-primary" aria-hidden="true" />
        <span class="truncate text-sm font-medium text-default">{{ title }}</span>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UBadge v-if="summary.auto_completed" color="success" variant="subtle">
          Abgeschlossen (≥ {{ AUTO_COMPLETE_WATCH_PERCENT }} %)
        </UBadge>
        <UBadge v-else color="neutral" variant="outline">{{ summary.watched_percent }} % gesehen</UBadge>
      </div>
    </div>

    <UAlert
      v-if="!safeSrc"
      color="error"
      variant="subtle"
      role="alert"
      title="Ungültige Videoquelle"
      description="Es sind nur HTTPS-, lokale oder relative Videopfade ohne Pfadumleitung erlaubt."
    />
    <UAlert
      v-else-if="mediaError"
      color="warning"
      variant="subtle"
      role="alert"
      title="Video konnte nicht geladen werden"
      description="Bitte prüfen Sie Verbindung oder Zugriffsberechtigung für diese Videoressource."
    />
    <video
      v-if="safeSrc && !mediaError"
      ref="videoRef"
      :src="safeSrc"
      controls
      preload="metadata"
      crossorigin="use-credentials"
      class="aspect-video w-full rounded-lg border border-default bg-default"
      @loadedmetadata="onLoadedMetadata"
      @timeupdate="onTimeUpdate"
      @ratechange="onRateChange"
      @pause="flushSync"
      @ended="onEnded"
      @error="mediaError = true"
    />

    <div class="grid gap-1.5">
      <UProgress :model-value="summary.watched_percent" :max="100" color="primary" size="sm" />
      <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
        <span class="tabular-nums">
          {{ formatClock(summary.position_secs) }} / {{ formatClock(summary.duration_secs) }} ·
          {{ (summary.playback_rate_hundredths / 100).toFixed(2).replace(/\.00$/, '') }}×
        </span>
        <span v-if="saving" role="status">Fortschritt wird gespeichert …</span>
        <span v-else-if="syncError" class="text-danger" role="alert">{{ syncError }}</span>
        <span v-else>Automatischer Abschluss ab {{ AUTO_COMPLETE_WATCH_PERCENT }} %</span>
      </div>
    </div>
  </div>
</template>
