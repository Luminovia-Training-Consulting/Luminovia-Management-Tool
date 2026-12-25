<script setup lang="ts">
import {
  formatSystemDateTime,
  shortSystemCommit,
  type HealthProbeResult,
} from '~/composables/admin/useAdminPlatformSystem'
import { editionLabel, type PlatformSystemOverview } from '~/lib/platform-system'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  installation: PlatformSystemOverview['installation']
  runtimeGuidance: PlatformSystemOverview['runtime_guidance']
  hasReleaseDrift: boolean
  copiedKey: string
  probingTarget: 'live' | 'ready' | undefined
  probeResults: Partial<Record<'live' | 'ready', HealthProbeResult>>
}>()

const emit = defineEmits<{
  copyField: [key: string, value: string | null]
  runProbe: [target: 'live' | 'ready']
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-4' }">
    <header class="flex flex-wrap items-start justify-between gap-3">
      <div class="flex min-w-0 items-start gap-2.5">
        <UIcon name="i-lucide-server-cog" class="mt-0.5 size-5 shrink-0 text-tone" aria-hidden="true" />
        <div class="min-w-0">
          <h3 class="font-display text-lg font-semibold tracking-tight">Release & Laufzeit</h3>
          <p class="text-sm text-muted">Versionsstand, Lizenzbindung und Hinweise zum sicheren Betrieb.</p>
        </div>
      </div>
      <div class="flex flex-wrap gap-2">
        <UBadge color="neutral" variant="subtle" class="bg-tone/15 text-tone ring-1 ring-inset ring-tone/30">
          {{ editionLabel(installation.edition) }}
        </UBadge>
        <UBadge
          :color="installation.lms_enabled ? 'success' : 'neutral'"
          :variant="installation.lms_enabled ? 'subtle' : 'outline'"
        >
          {{ installation.lms_enabled ? 'LMS aktiv' : 'LMS deaktiviert' }}
        </UBadge>
        <UBadge v-if="hasReleaseDrift" color="warning" variant="subtle">Release-Abweichung</UBadge>
        <UBadge
          v-else-if="installation.installed_release && installation.licensed_release"
          color="success"
          variant="subtle"
        >
          Releases synchron
        </UBadge>
      </div>
    </header>

    <dl class="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-5">
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Installiertes Release</dt>
        <dd class="mt-0.5 flex flex-wrap items-center gap-1.5 font-mono text-sm font-medium">
          <span :title="installation.installed_release ?? undefined">
            {{ shortSystemCommit(installation.installed_release) }}
          </span>
          <UButton
            v-if="installation.installed_release"
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            class="size-9 min-h-0 rounded-full"
            :icon="copiedKey === 'installed' ? 'i-lucide-check' : 'i-lucide-copy'"
            aria-label="Installiertes Release kopieren"
            @click="emit('copyField', 'installed', installation.installed_release)"
          />
        </dd>
      </div>
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Lizenziertes Release</dt>
        <dd class="mt-0.5 flex flex-wrap items-center gap-1.5 font-mono text-sm font-medium">
          <span :title="installation.licensed_release ?? undefined">
            {{ shortSystemCommit(installation.licensed_release) }}
          </span>
          <UButton
            v-if="installation.licensed_release"
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            class="size-9 min-h-0 rounded-full"
            :icon="copiedKey === 'licensed' ? 'i-lucide-check' : 'i-lucide-copy'"
            aria-label="Lizenziertes Release kopieren"
            @click="emit('copyField', 'licensed', installation.licensed_release)"
          />
        </dd>
      </div>
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Serverzeit</dt>
        <dd class="mt-0.5 font-medium tabular-nums">
          {{ formatSystemDateTime(installation.server_time) }}
        </dd>
      </div>
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Updater-Dienst</dt>
        <dd class="mt-0.5 flex flex-wrap items-center gap-1.5 font-mono text-xs font-medium break-all">
          <span>{{ runtimeGuidance.updater_unit }}</span>
          <UButton
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            class="size-9 min-h-0 shrink-0 rounded-full"
            :icon="copiedKey === 'updater' ? 'i-lucide-check' : 'i-lucide-copy'"
            aria-label="Updater-Dienst kopieren"
            @click="emit('copyField', 'updater', runtimeGuidance.updater_unit)"
          />
        </dd>
      </div>
      <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
        <dt class="text-xs text-muted">Sicherungsmodus</dt>
        <dd class="mt-0.5 font-mono text-xs font-medium break-all">
          {{ runtimeGuidance.backup_mode }}
        </dd>
      </div>
    </dl>

    <div class="flex flex-wrap items-center gap-2">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-activity"
        class="rounded-full"
        :disabled="Boolean(probingTarget)"
        @click="emit('runProbe', 'live')"
      >
        {{ probingTarget === 'live' ? 'Prüfe …' : `Live-Probe (${runtimeGuidance.health_live_path})` }}
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-activity"
        class="rounded-full"
        :disabled="Boolean(probingTarget)"
        @click="emit('runProbe', 'ready')"
      >
        {{ probingTarget === 'ready' ? 'Prüfe …' : `Ready-Probe (${runtimeGuidance.health_ready_path})` }}
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        :icon="copiedKey === 'health_live' ? 'i-lucide-check' : 'i-lucide-copy'"
        class="rounded-full"
        @click="emit('copyField', 'health_live', runtimeGuidance.health_live_path)"
      >
        Live-Pfad kopieren
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        :icon="copiedKey === 'health_ready' ? 'i-lucide-check' : 'i-lucide-copy'"
        class="rounded-full"
        @click="emit('copyField', 'health_ready', runtimeGuidance.health_ready_path)"
      >
        Ready-Pfad kopieren
      </UButton>
    </div>

    <UAlert
      v-if="probeResults.live"
      :color="probeResults.live.ok ? 'success' : 'error'"
      variant="subtle"
      :role="probeResults.live.ok ? 'status' : 'alert'"
      :description="probeResults.live.message"
    />
    <UAlert
      v-if="probeResults.ready"
      :color="probeResults.ready.ok ? 'success' : 'error'"
      variant="subtle"
      :role="probeResults.ready.ok ? 'status' : 'alert'"
      :description="probeResults.ready.message"
    />

    <UAlert color="info" variant="subtle" role="status" title="Betriebs- und Sicherungshinweise">
      <template #description>
        Updates erfolgen ausschließlich signiert über
        <code class="font-mono text-xs">{{ runtimeGuidance.updater_unit }}</code>
        (Sicherungsmodus:
        <code class="font-mono text-xs">{{ runtimeGuidance.backup_mode }}</code>). Vor jedem Upgrade sollten
        PostgreSQL-Datenbank und Dateispeicher gemeinsam gesichert werden. Die laufende Dienstverfügbarkeit
        kann über
        <code class="font-mono text-xs">{{ runtimeGuidance.health_live_path }}</code>
        und
        <code class="font-mono text-xs">{{ runtimeGuidance.health_ready_path }}</code>
        überwacht werden. Es werden keine Geheimnisse oder Zugangsdaten angezeigt.
      </template>
    </UAlert>
  </UCard>
</template>
