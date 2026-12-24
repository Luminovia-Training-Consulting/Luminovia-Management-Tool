<script setup lang="ts">
import { computed } from 'vue'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { jobCustomer, jobMode, jobStatus, jobTime, jobTotal, type JobCard } from '~/lib/jobs'
import { cn } from '~/lib/utils'

const props = withDefaults(defineProps<{ job: JobCard; selected: boolean; index?: number }>(), { index: 0 })
defineEmits<{ select: [id: string] }>()
const fee = computed(() => jobTotal(props.job))
const accent = computed(() => featureAccent(props.index))
const place = computed(() =>
  props.job.dispatch_only ? '' : props.job.location || (props.job.delivery_type === 'online' ? 'Online' : ''),
)
</script>

<template>
  <li class="list-row-virtual min-w-0">
    <UButton
      type="button"
      color="neutral"
      variant="ghost"
      :aria-expanded="selected"
      :class="
        cn(
          'group flex h-full w-full flex-col items-stretch justify-start gap-4 rounded-2xl border border-hairline/90 p-5 text-left font-normal whitespace-normal shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:bg-transparent hover:shadow-md',
          accentCardClass(accent),
          selected && 'ring-2 ring-primary/40',
        )
      "
      @click="$emit('select', job.id)"
    >
      <span class="flex flex-wrap items-center justify-between gap-2">
        <UBadge color="neutral" variant="outline" class="rounded-full px-2.5 font-semibold">{{
          jobMode(job)
        }}</UBadge>
        <UBadge
          :color="job.status === 'published' ? 'success' : 'neutral'"
          variant="soft"
          class="rounded-full px-2.5 font-semibold"
          >{{ jobStatus[job.status] }}</UBadge
        >
      </span>
      <span class="grid min-w-0 gap-1.5">
        <span v-if="jobCustomer(job)" class="text-xs font-semibold text-muted-foreground wrap-anywhere">{{
          jobCustomer(job)
        }}</span>
        <span class="flex items-start gap-3">
          <strong
            class="min-w-0 flex-1 font-display text-lg leading-snug font-bold tracking-tight wrap-anywhere text-foreground"
            >{{ job.title }}</strong
          >
          <UIcon
            name="i-lucide-arrow-up-right"
            class="mt-1 size-5 shrink-0 text-muted-foreground transition-transform duration-200 group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-foreground"
            aria-hidden="true"
          />
        </span>
        <span
          v-if="job.description && !job.dispatch_only"
          class="line-clamp-2 text-sm text-muted-foreground wrap-anywhere"
          >{{ job.description }}</span
        >
      </span>
      <span class="grid gap-1.5 text-sm text-muted-foreground">
        <span class="inline-flex items-center gap-2">
          <UIcon
            name="i-lucide-calendar-days"
            :class="cn('size-4 shrink-0', accent.ink)"
            aria-hidden="true"
          />
          {{ job.first_starts_at ? jobTime(job.time_zone, job.first_starts_at) : 'Termin offen' }}
        </span>
        <span v-if="place" class="inline-flex min-w-0 items-center gap-2">
          <UIcon
            :name="job.delivery_type === 'online' ? 'i-lucide-monitor' : 'i-lucide-map-pin'"
            :class="cn('size-4 shrink-0', accent.ink)"
            aria-hidden="true"
          />
          <span class="wrap-anywhere">{{ place }}</span>
        </span>
      </span>
      <span class="mt-auto flex items-end justify-between gap-3 border-t border-hairline pt-4">
        <span class="grid min-w-0 gap-0.5">
          <span
            v-if="fee"
            class="font-display text-2xl font-bold tracking-tight text-foreground tabular-nums"
            >{{ fee }}</span
          >
          <span class="text-xs text-muted-foreground">
            <template v-if="fee">Dozierendenhonorar · </template>{{ job.session_count }}
            {{ job.session_count === 1 ? 'Termin' : 'Termine' }}
          </span>
        </span>
        <span
          aria-hidden="true"
          class="grid size-11 shrink-0 place-items-center rounded-full bg-primary/15 text-primary transition-colors duration-200 group-hover:bg-primary group-hover:text-primary-foreground"
        >
          <UIcon name="i-lucide-arrow-up-right" class="size-5" />
        </span>
      </span>
    </UButton>
  </li>
</template>
