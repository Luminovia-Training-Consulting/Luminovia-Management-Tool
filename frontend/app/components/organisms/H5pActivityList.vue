<script setup lang="ts">
import type { CourseH5pPackage } from '~/lib/h5p-playback'

defineProps<{
  packages: CourseH5pPackage[]
  hostAvailable: boolean
  canPublish: boolean
  busy: boolean
  loadingLaunch: boolean
}>()

const emit = defineEmits<{
  open: [item: CourseH5pPackage]
  withdraw: [item: CourseH5pPackage]
}>()
</script>

<template>
  <p v-if="!packages.length" class="text-sm text-muted">Keine H5P-Aktivitäten veröffentlicht.</p>
  <ul v-else class="grid gap-3">
    <li
      v-for="item in packages"
      :key="item.id"
      class="flex flex-wrap items-start justify-between gap-3 rounded-xl border border-default bg-elevated/40 p-3"
    >
      <div class="min-w-0 flex-1 space-y-1">
        <p class="break-words font-medium text-default">{{ item.title }}</p>
        <div class="flex flex-wrap items-center gap-2">
          <UBadge v-if="item.practice" color="neutral" variant="outline" size="sm">Übung</UBadge>
          <UBadge v-if="item.progress?.completed" color="success" variant="subtle" size="sm">
            Abgeschlossen
          </UBadge>
          <UBadge
            v-if="item.progress?.score !== null && item.progress?.score !== undefined"
            color="info"
            variant="subtle"
            size="sm"
            class="tabular-nums"
          >
            {{ Math.round(item.progress.score * 100) }} %
          </UBadge>
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-play"
          class="rounded-full"
          :disabled="!hostAvailable || loadingLaunch || busy"
          @click="emit('open', item)"
        >
          Öffnen
        </UButton>
        <UButton
          v-if="canPublish"
          color="neutral"
          variant="ghost"
          size="sm"
          icon="i-lucide-eye-off"
          class="rounded-full"
          :disabled="busy"
          @click="emit('withdraw', item)"
        >
          Zurückziehen
        </UButton>
      </div>
    </li>
  </ul>
</template>
