<script setup lang="ts">
import { CalendarDays, ChevronRight } from 'lucide-vue-next'
import { computed } from 'vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { jobCustomer, jobMode, jobStatus, jobTime, jobTotal, type JobCard } from '~/lib/jobs'
import { cn } from '~/lib/utils'

const props = defineProps<{ job: JobCard; selected: boolean }>()
defineEmits<{ select: [id: string] }>()
const fee = computed(() => jobTotal(props.job))
</script>

<template>
  <li>
    <Button
      variant="ghost"
      :aria-expanded="selected"
      :class="
        cn(
          'group h-auto w-full justify-start gap-4 rounded-lg p-4 text-left whitespace-normal transition-all duration-150 hover:bg-surface-muted/60',
          selected && 'bg-primary/5 shadow-2xs ring-1 ring-primary/25',
        )
      "
      @click="$emit('select', job.id)"
    >
      <span class="grid min-w-0 flex-1 gap-2">
        <span class="flex flex-wrap items-center gap-2">
          <strong class="font-semibold wrap-anywhere">{{ job.title }}</strong>
          <Badge :variant="job.status === 'published' ? 'success' : 'secondary'">{{
            jobStatus[job.status]
          }}</Badge>
        </span>
        <span class="text-sm font-normal text-muted-foreground wrap-anywhere">
          {{
            [jobCustomer(job), jobMode(job), !job.dispatch_only && job.location].filter(Boolean).join(' · ')
          }}
        </span>
        <span class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
          <CalendarDays aria-hidden="true" />
          <span>{{
            job.first_starts_at ? jobTime(job.time_zone, job.first_starts_at) : 'Termin offen'
          }}</span>
          <span>{{ job.session_count }} {{ job.session_count === 1 ? 'Termin' : 'Termine' }}</span>
          <span v-if="fee" class="ml-auto font-semibold text-foreground tabular-nums">{{ fee }}</span>
        </span>
      </span>
      <ChevronRight
        class="shrink-0 text-muted-foreground transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-foreground"
        aria-hidden="true"
      />
    </Button>
  </li>
</template>
