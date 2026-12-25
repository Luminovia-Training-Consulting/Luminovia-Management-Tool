<script setup lang="ts">
import type { OverviewCourseItem } from '~/lib/dashboard'
import { courseTime } from '~/lib/course-library'
import { portalCardClass, toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
import AsyncState from '~/components/molecules/AsyncState.vue'

defineProps<{
  courses: readonly OverviewCourseItem[]
  state: 'idle' | 'loading' | 'unavailable' | 'denied'
}>()

const emit = defineEmits<{
  retry: []
}>()

const phaseMeta: Record<
  OverviewCourseItem['phase'],
  { label: string; color: 'success' | 'info' | 'neutral'; variant: 'subtle' | 'outline' }
> = {
  running: { label: 'Laufend', color: 'success', variant: 'subtle' },
  upcoming: { label: 'Bevorstehend', color: 'info', variant: 'subtle' },
  unscheduled: { label: 'Ohne Termin', color: 'neutral', variant: 'outline' },
}

const offerColors: Record<OverviewCourseItem['offerVariant'], 'success' | 'warning' | 'neutral'> = {
  success: 'success',
  warning: 'warning',
  secondary: 'neutral',
  outline: 'neutral',
}
</script>

<template>
  <UCard
    v-if="state !== 'denied'"
    :class="cn(portalCardClass({ accent: 'mint', surface: 'tile' }), 'min-w-0')"
    :ui="{ body: 'grid min-w-0 gap-3.5 p-4 sm:p-5' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-center gap-3">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
          <UIcon name="i-lucide-book-open" class="size-5" aria-hidden="true" />
        </span>
        <div class="min-w-0">
          <h2 class="font-display text-lg font-semibold tracking-tight">Aktive &amp; kommende Kurse</h2>
          <p class="text-xs text-muted">Aktuelle Durchführungen direkt öffnen</p>
        </div>
      </div>
      <UButton
        to="/courses"
        color="neutral"
        variant="outline"
        size="sm"
        trailing-icon="i-lucide-arrow-right"
        class="rounded-full"
      >
        Alle Kurse
      </UButton>
    </div>

    <div v-if="state === 'loading' && !courses.length" role="status" class="grid gap-2.5 sm:grid-cols-2">
      <span class="sr-only">Kurse werden geladen</span>
      <USkeleton v-for="i in 4" :key="i" class="h-24 w-full rounded-xl" />
    </div>
    <AsyncState
      v-else-if="state === 'unavailable' && !courses.length"
      state="unavailable"
      message="Kurse konnten nicht geladen werden."
      @retry="emit('retry')"
    />
    <AsyncState
      v-else-if="!courses.length"
      state="empty"
      message="Derzeit sind keine aktiven oder kommenden Kurse hinterlegt."
    />
    <ul v-else class="grid min-w-0 gap-2.5 sm:grid-cols-2">
      <li v-for="(item, index) in courses" :key="item.id" class="min-w-0">
        <NuxtLink
          :to="{ path: '/courses', query: { run: item.id } }"
          :class="
            cn(
              'group flex h-full min-w-0 flex-col justify-between gap-2 rounded-xl border border-hairline/90 border-t-[3px] border-t-tone bg-surface-muted/40 p-3.5 text-left transition-all duration-150 hover:-translate-y-0.5 hover:border-tone/50 hover:bg-tone/10 hover:shadow-sm motion-reduce:hover:translate-y-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none',
              toneClass[toneAt(index)],
            )
          "
        >
          <div class="grid min-w-0 gap-1.5">
            <div class="flex flex-wrap items-center gap-1.5">
              <UBadge :color="phaseMeta[item.phase].color" :variant="phaseMeta[item.phase].variant" size="sm">
                {{ phaseMeta[item.phase].label }}
              </UBadge>
              <UBadge
                v-if="item.offerLabel !== 'Ohne Auftrag'"
                :color="offerColors[item.offerVariant]"
                :variant="item.offerVariant === 'outline' ? 'outline' : 'soft'"
                size="sm"
              >
                {{ item.offerLabel }}
              </UBadge>
            </div>
            <div class="flex items-start justify-between gap-2">
              <span class="min-w-0 font-display text-sm font-semibold wrap-anywhere">{{ item.title }}</span>
              <UIcon
                name="i-lucide-arrow-up-right"
                class="mt-0.5 size-4 shrink-0 text-muted transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-tone"
                aria-hidden="true"
              />
            </div>
          </div>
          <div class="grid gap-1 text-xs text-muted">
            <span v-if="item.nextSessionAt" class="flex min-w-0 items-center gap-1.5 tabular-nums">
              <UIcon name="i-lucide-calendar-days" class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
              <span class="truncate">{{ courseTime(item.nextSessionAt, item.timeZone) }}</span>
            </span>
            <span v-if="item.organisationName" class="flex min-w-0 items-center gap-1.5">
              <UIcon name="i-lucide-building-2" class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
              <span class="truncate">{{ item.organisationName }}</span>
            </span>
            <span v-if="item.deliveryType" class="flex min-w-0 items-center gap-1.5">
              <UIcon
                :name="item.deliveryType === 'online' ? 'i-lucide-monitor' : 'i-lucide-map-pin'"
                class="size-3.5 shrink-0 text-tone"
                aria-hidden="true"
              />
              <span>{{ item.deliveryType === 'online' ? 'Online' : 'Vor Ort' }}</span>
            </span>
          </div>
        </NuxtLink>
      </li>
    </ul>
  </UCard>
</template>
