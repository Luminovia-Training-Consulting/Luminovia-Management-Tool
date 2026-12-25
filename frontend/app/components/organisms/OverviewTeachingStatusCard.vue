<script setup lang="ts">
import type { AvailabilityEntry } from '~/lib/availability'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  todayAvailable: AvailabilityEntry | null
  todayUnavailable: AvailabilityEntry | null
  availabilityBusy: boolean
  availabilityError: string
  pendingSubstitutions: number
  online: boolean
  lmsEnabled: boolean
}>()

const emit = defineEmits<{
  toggleAvailability: []
}>()
</script>

<template>
  <UCard
    :class="portalCardClass({ accent: 'mint', surface: 'tile' })"
    :ui="{ body: 'flex min-w-0 flex-wrap items-center justify-between gap-3 p-4' }"
  >
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        type="button"
        size="sm"
        :color="todayAvailable ? 'primary' : 'neutral'"
        :variant="todayAvailable ? 'soft' : 'outline'"
        :icon="todayAvailable ? 'i-lucide-calendar-check-2' : 'i-lucide-calendar-x-2'"
        :disabled="availabilityBusy || !online"
        class="rounded-full"
        @click="emit('toggleAvailability')"
      >
        {{
          todayAvailable
            ? 'Heute verfügbar (ändern)'
            : todayUnavailable
              ? 'Heute abwesend (Kalender)'
              : 'Heute als verfügbar markieren'
        }}
      </UButton>
      <UButton
        v-if="pendingSubstitutions > 0"
        to="/orders"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
      >
        <span>Offene Vertretungen</span>
        <UBadge color="warning" variant="soft" class="tabular-nums">{{ pendingSubstitutions }}</UBadge>
      </UButton>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        v-if="lmsEnabled"
        to="/lms"
        size="sm"
        color="primary"
        variant="solid"
        icon="i-lucide-graduation-cap"
        class="rounded-full"
      >
        Lernplattform öffnen
      </UButton>
      <UButton to="/calendar" size="sm" color="neutral" variant="ghost" class="rounded-full">
        Verfügbarkeit planen
      </UButton>
    </div>
    <UAlert
      v-if="availabilityError"
      color="error"
      variant="soft"
      role="alert"
      :description="availabilityError"
      class="w-full"
    />
  </UCard>
</template>
