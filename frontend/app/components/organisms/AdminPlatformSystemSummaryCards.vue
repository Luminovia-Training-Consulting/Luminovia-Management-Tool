<script setup lang="ts">
import { formatSystemCount, formatSystemDateTime } from '~/composables/admin/useAdminPlatformSystem'
import type { PlatformSystemOverview } from '~/lib/platform-system'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  mailQueue: PlatformSystemOverview['mail_queue']
  audit: PlatformSystemOverview['audit']
  entities: PlatformSystemOverview['entities']
}>()
</script>

<template>
  <section aria-label="Mail-Zustand und Aktivitätsprotokoll" class="grid min-w-0 gap-4 md:grid-cols-2">
    <UCard :class="portalCardClass({ accent: 'yellow' })" :ui="{ body: 'grid min-w-0 gap-4' }">
      <header class="flex items-start justify-between gap-3">
        <div class="flex min-w-0 items-start gap-2.5">
          <UIcon name="i-lucide-mail-warning" class="mt-0.5 size-5 shrink-0 text-tone" aria-hidden="true" />
          <div class="min-w-0">
            <h3 class="font-display text-lg font-semibold tracking-tight">Mail-Zustand</h3>
            <p class="text-sm text-muted">Aktuelle Auslieferungswarteschlange.</p>
          </div>
        </div>
        <UBadge :color="mailQueue.failed > 0 ? 'warning' : 'success'" variant="subtle">
          {{ mailQueue.failed > 0 ? 'Prüfung nötig' : 'Unauffällig' }}
        </UBadge>
      </header>
      <div class="grid gap-3 sm:grid-cols-2">
        <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
          <p class="text-xs text-muted">Ausstehend</p>
          <p class="font-display text-xl font-semibold tabular-nums">
            {{ formatSystemCount(mailQueue.pending) }}
          </p>
        </div>
        <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
          <p class="text-xs text-muted">Fehlgeschlagen / unsicher</p>
          <p class="font-display text-xl font-semibold tabular-nums">
            {{ formatSystemCount(mailQueue.failed) }}
          </p>
        </div>
      </div>
      <div>
        <UButton
          to="/admin/mail"
          color="neutral"
          variant="outline"
          size="sm"
          trailing-icon="i-lucide-arrow-right"
          class="rounded-full"
        >
          E-Mail und Zustellung öffnen
        </UButton>
      </div>
    </UCard>

    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-4' }">
      <header class="flex items-start gap-2.5">
        <UIcon name="i-lucide-scroll-text" class="mt-0.5 size-5 shrink-0 text-tone" aria-hidden="true" />
        <div class="min-w-0">
          <h3 class="font-display text-lg font-semibold tracking-tight">Aktivitätsprotokoll</h3>
          <p class="text-sm text-muted">Gesamtanzahl erfasster Audit-Ereignisse.</p>
        </div>
      </header>
      <div class="grid gap-3 sm:grid-cols-2">
        <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
          <p class="text-xs text-muted">Ereignisse gesamt</p>
          <p class="font-display text-xl font-semibold tabular-nums">
            {{ formatSystemCount(audit.events_total) }}
          </p>
        </div>
        <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
          <p class="text-xs text-muted">Letztes Ereignis</p>
          <p class="text-sm font-medium tabular-nums">
            {{ formatSystemDateTime(audit.latest_event_at) }}
          </p>
        </div>
      </div>
      <div>
        <UButton
          to="/admin/audit"
          color="neutral"
          variant="outline"
          size="sm"
          trailing-icon="i-lucide-arrow-right"
          class="rounded-full"
        >
          Aktivitätsprotokoll öffnen
        </UButton>
      </div>
    </UCard>
  </section>

  <slot />

  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4' }">
    <header class="space-y-0.5">
      <h3 class="font-display text-lg font-semibold tracking-tight">Aktive Plattformdaten</h3>
      <p class="text-sm text-muted">Aggregierte Bestandszahlen ohne personenbezogene Details.</p>
    </header>
    <dl class="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-4">
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Unternehmen</dt>
        <dd class="mt-0.5 font-display text-lg font-semibold tabular-nums">
          {{ formatSystemCount(entities.organisations) }}
        </dd>
      </div>
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Kursvorlagen</dt>
        <dd class="mt-0.5 font-display text-lg font-semibold tabular-nums">
          {{ formatSystemCount(entities.course_templates) }}
        </dd>
      </div>
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Aktive Kurse</dt>
        <dd class="mt-0.5 font-display text-lg font-semibold tabular-nums">
          {{ formatSystemCount(entities.course_runs) }}
        </dd>
      </div>
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Besetzte Aufträge</dt>
        <dd class="mt-0.5 font-display text-lg font-semibold tabular-nums">
          {{ formatSystemCount(entities.jobs_filled) }}
        </dd>
      </div>
    </dl>
  </UCard>
</template>
