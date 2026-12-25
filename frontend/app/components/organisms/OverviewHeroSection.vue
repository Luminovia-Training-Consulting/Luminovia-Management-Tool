<script setup lang="ts">
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import OverviewMetrics from '~/components/molecules/OverviewMetrics.vue'
import OverviewSearch from '~/components/molecules/OverviewSearch.vue'
import type { Dashboard, DashboardScope } from '~/lib/dashboard'

defineProps<{
  day: string
  greeting: string
  unreadCount: number
  portalSearch: boolean
  online: boolean
  scope: DashboardScope | undefined
  scopeState: 'loading' | 'unavailable' | 'denied'
  rolesError: 'unavailable' | 'denied' | null
  summary: Dashboard | undefined
  summaryState: 'loading' | 'unavailable' | 'denied'
}>()

const emit = defineEmits<{
  search: [term: string]
  retryRoles: []
  retryScope: []
  retrySummary: []
}>()
</script>

<template>
  <PageHeader
    accent="blue"
    :level="2"
    :eyebrow="day"
    :title="greeting"
    description="Kurse, Aufträge und Zusammenarbeit – dein Überblick für heute."
  >
    <template #actions>
      <UButton
        v-if="unreadCount > 0"
        to="/notifications"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-bell"
        class="rounded-full"
      >
        <span class="tabular-nums">{{ unreadCount }}</span> ungelesen
      </UButton>
      <UButton
        to="/settings"
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-sliders-horizontal"
        class="rounded-full"
      >
        Ansicht anpassen
      </UButton>
    </template>
  </PageHeader>
  <OverviewSearch v-if="portalSearch" @submit="emit('search', $event)" />
  <div v-if="!online" role="status" class="rounded-2xl border bg-default p-4 text-sm">
    Keine Verbindung. Die Übersicht wird nach dem Verbinden aktualisiert.
  </div>
  <div
    v-else-if="
      (!scope && !rolesError && scopeState === 'loading') ||
      (scope?.summary && !summary && summaryState === 'loading')
    "
    role="status"
    class="grid grid-cols-2 gap-3 sm:grid-cols-3"
  >
    <span class="sr-only">Übersicht wird geladen</span>
    <USkeleton
      v-for="i in 3"
      :key="i"
      class="h-28 rounded-2xl"
      :class="i === 3 && 'col-span-2 sm:col-span-1'"
    />
  </div>
  <AsyncState v-else-if="!scope && rolesError" :state="rolesError" @retry="emit('retryRoles')" />
  <AsyncState v-else-if="!scope" :state="scopeState" @retry="emit('retryScope')" />
  <OverviewMetrics v-else-if="summary" :company="scope.company" :summary="summary" />
  <AsyncState v-else-if="scope.summary" :state="summaryState" @retry="emit('retrySummary')" />
</template>
