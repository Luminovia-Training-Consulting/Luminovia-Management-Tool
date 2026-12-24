<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import { computed, defineAsyncComponent, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { portalCardClass } from '~/lib/tones'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { activeAdmin, adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import {
  documentKindLabel,
  documentStatusLabel,
  editionLabel,
  formatBytes,
  readPlatformSystemOverview,
  type PlatformSystemOverview,
} from '~/lib/platform-system'

const FinanceBarChart = defineAsyncComponent(() => import('~/components/atoms/FinanceBarChart.vue'))
const FinanceDonut = defineAsyncComponent(() => import('~/components/atoms/FinanceDonut.vue'))

const client = usePortal()
const { session, permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded, error: rolesError, retry: retryRoles } = useSessionRoles()

const overview = shallowRef<PlatformSystemOverview>()
const loading = ref(false)
const failure = ref<'denied' | 'unavailable'>()
const retryTick = ref(0)
const copiedKey = ref('')
const probingTarget = ref<'live' | 'ready'>()
const probeResults = shallowRef<
  Partial<Record<'live' | 'ready', { ok: boolean; status: number; durationMs: number; message: string }>>
>({})
const storageSortKey = ref<'label' | 'document_count' | 'total_bytes' | 'share'>('total_bytes')
const storageSortDir = ref<'asc' | 'desc'>('desc')

let controller: AbortController | undefined
let probeController: AbortController | undefined
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => {
  controller?.abort()
  probeController?.abort()
  clearTimeout(copyTimer)
})

async function copyField(key: string, value: string | null) {
  if (!value) return
  try {
    await navigator.clipboard.writeText(value)
    copiedKey.value = key
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 2000)
  } catch {
    copiedKey.value = ''
  }
}

async function runHealthProbe(target: 'live' | 'ready') {
  const path =
    target === 'live'
      ? overview.value?.runtime_guidance.health_live_path
      : overview.value?.runtime_guidance.health_ready_path
  const label = target === 'live' ? 'Live-Probe' : 'Ready-Probe'
  if (!path || probingTarget.value) return
  probeController?.abort()
  const current = new AbortController()
  probeController = current
  probingTarget.value = target
  const nextResults = { ...probeResults.value }
  delete nextResults[target]
  probeResults.value = nextResults
  const started = performance.now()
  try {
    const response = await fetch(path, {
      cache: 'no-store',
      credentials: 'omit',
      signal: AbortSignal.any([current.signal, AbortSignal.timeout(10_000)]),
    })
    const durationMs = Math.round(performance.now() - started)
    if (current.signal.aborted) return
    probeResults.value = {
      ...probeResults.value,
      [target]: {
        ok: response.ok,
        status: response.status,
        durationMs,
        message: response.ok
          ? `${label} erfolgreich: HTTP ${response.status} in ${durationMs} ms.`
          : `${label} meldet HTTP ${response.status} (${durationMs} ms).`,
      },
    }
  } catch {
    if (!current.signal.aborted) {
      const durationMs = Math.round(performance.now() - started)
      probeResults.value = {
        ...probeResults.value,
        [target]: {
          ok: false,
          status: 0,
          durationMs,
          message: `${label} unter ${path} nicht erreichbar (${durationMs} ms).`,
        },
      }
    }
  } finally {
    if (probeController === current) probingTarget.value = undefined
  }
}

function toggleStorageSort(key: 'label' | 'document_count' | 'total_bytes' | 'share') {
  if (storageSortKey.value === key) {
    storageSortDir.value = storageSortDir.value === 'asc' ? 'desc' : 'asc'
  } else {
    storageSortKey.value = key
    storageSortDir.value = key === 'label' ? 'asc' : 'desc'
  }
}

function exportStorageCsv() {
  if (!kindRows.value.length) return
  downloadCsv(
    'luminovia-speicheraufschluesselung.csv',
    ['Dokumenttyp', 'Schlüssel', 'Anzahl', 'Bytes', 'Größe', 'Anteil (%)'],
    kindRows.value.map((row) => [
      row.label,
      row.kind,
      row.document_count,
      row.total_bytes,
      formatBytes(row.total_bytes),
      row.share,
    ]),
  )
}

function exportDiagnosticsJson() {
  if (!overview.value) return
  saveBlob(
    new Blob([JSON.stringify(overview.value, null, 2)], { type: 'application/json' }),
    `luminovia-system-diagnose-${new Date().toISOString().slice(0, 10)}.json`,
  )
}

function onRetry() {
  if (rolesError.value) retryRoles()
  retryTick.value++
}

async function load() {
  controller?.abort()
  const current = new AbortController()
  controller = current
  loading.value = true
  failure.value = undefined
  try {
    if (!client || !session.value) throw new Error('denied')
    if (rolesError.value) {
      overview.value = undefined
      failure.value = rolesError.value
      return
    }
    if (!rolesLoaded.value) return
    const active = await activeAdmin(
      {
        client,
        session: session.value,
        permissions: permissions.value,
        signal: current.signal,
      },
      roles.value,
    )
    if (current.signal.aborted) return
    const result = await readPlatformSystemOverview(active, current.signal)
    if (current.signal.aborted) return
    overview.value = result
  } catch (cause) {
    if (!current.signal.aborted) {
      overview.value = undefined
      failure.value = adminFailure(cause)
    }
  } finally {
    if (controller === current) loading.value = false
  }
}

watch(
  [() => session.value?.user.id, () => permissions.value.join(','), rolesLoaded, rolesError, retryTick],
  () => {
    void load()
  },
  { immediate: true },
)

const hasReleaseDrift = computed(() => {
  const installed = overview.value?.installation.installed_release
  const licensed = overview.value?.installation.licensed_release
  return Boolean(installed && licensed && installed !== licensed)
})

const donutEntries = computed(() =>
  (overview.value?.storage.by_kind ?? []).map((entry) => ({
    label: documentKindLabel(entry.kind),
    value: entry.total_bytes,
  })),
)

const statusLabels = computed(() =>
  (overview.value?.storage.by_status ?? []).map((entry) => documentStatusLabel(entry.status)),
)

const statusSeries = computed(() => [
  {
    key: 'documents',
    label: 'Dokumente',
    values: (overview.value?.storage.by_status ?? []).map((entry) => entry.document_count),
  },
])

const kindRows = computed(() => {
  const totalBytes = overview.value?.storage.total_bytes ?? 0
  const list = (overview.value?.storage.by_kind ?? []).map((entry) => ({
    ...entry,
    label: documentKindLabel(entry.kind),
    share: totalBytes > 0 ? Math.round((entry.total_bytes / totalBytes) * 1000) / 10 : 0,
  }))
  const dir = storageSortDir.value === 'asc' ? 1 : -1
  return [...list].sort((a, b) => {
    if (storageSortKey.value === 'label') return dir * a.label.localeCompare(b.label, 'de')
    return dir * (a[storageSortKey.value] - b[storageSortKey.value])
  })
})

const formatDateTime = (value: string | null) =>
  value ? new Date(value).toLocaleString('de-DE') : 'Noch keine Einträge'

const shortCommit = (value: string | null) => (value ? value.slice(0, 12) : 'Nicht gesetzt')
const formatCount = (value: number) => value.toLocaleString('de-DE')

type StorageKindRow = PlatformSystemOverview['storage']['by_kind'][number] & {
  label: string
  share: number
}

const storageColumns: TableColumn<StorageKindRow>[] = [
  {
    accessorKey: 'label',
    header: 'Dokumenttyp',
    enableSorting: true,
    meta: {
      class: {
        th: 'px-4 py-2.5 text-left',
        td: 'px-4 py-2.5 text-left font-medium text-foreground',
      },
    },
  },
  {
    accessorKey: 'document_count',
    header: 'Anzahl',
    enableSorting: true,
    meta: {
      class: {
        th: 'px-4 py-2.5 text-right',
        td: 'px-4 py-2.5 text-right tabular-nums text-foreground',
      },
    },
  },
  {
    accessorKey: 'total_bytes',
    header: 'Volumen',
    enableSorting: true,
    meta: {
      class: {
        th: 'px-4 py-2.5 text-right',
        td: 'px-4 py-2.5 text-right tabular-nums text-foreground',
      },
    },
  },
  {
    accessorKey: 'share',
    header: 'Anteil',
    enableSorting: true,
    meta: {
      class: {
        th: 'px-4 py-2.5 text-right',
        td: 'px-4 py-2.5 text-right tabular-nums text-foreground',
      },
    },
  },
]

const storageSorting = computed(() => [{ id: storageSortKey.value, desc: storageSortDir.value === 'desc' }])

const tableUi = {
  root: 'w-full min-w-0 overflow-x-auto rounded-2xl border border-hairline bg-card shadow-2xs',
  base: 'w-full border-collapse text-left text-sm',
  thead: 'bg-surface-muted/60',
  tbody: 'divide-y divide-hairline/70 [&>tr]:transition-colors [&>tr:hover]:bg-surface-muted/40',
  th: 'px-4 py-2.5 font-display text-xs font-semibold tracking-wider text-muted-foreground uppercase',
  td: 'px-4 py-2.5 text-sm text-foreground',
}
</script>

<template>
  <div class="grid min-w-0 gap-5">
    <PageHeader
      :level="2"
      accent="lilac"
      title="System, Speicher & Releases"
      description="Schreibgeschützte Übersicht über Edition, Speicherbelegung, Mail-Warteschlange, Audit-Aktivität und Laufzeithinweise."
    >
      <template #actions>
        <UButton
          v-if="overview"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="loading"
          @click="exportDiagnosticsJson"
        >
          Diagnose-JSON
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          icon="i-lucide-refresh-cw"
          class="rounded-full"
          :disabled="loading"
          @click="onRetry"
        >
          Aktualisieren
        </UButton>
      </template>
    </PageHeader>

    <AsyncState v-if="failure" :state="failure" @retry="onRetry" />
    <AsyncState v-else-if="!overview" state="loading" />

    <template v-else>
      <section aria-label="Kennzahlen" class="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <FinanceKpi
          tone="lilac"
          label="Dokumente gesamt"
          :value="formatCount(overview.storage.total_documents)"
          :hint="`${formatCount(overview.storage.active_documents)} aktiv · ${formatCount(overview.storage.archived_documents)} archiviert`"
        />
        <FinanceKpi
          tone="blue"
          label="Speicherbelegung"
          :value="formatBytes(overview.storage.total_bytes)"
          :hint="`${formatCount(overview.storage.version_count)} Versionen (${formatBytes(overview.storage.version_bytes)})`"
        />
        <FinanceKpi
          tone="mint"
          label="Aktive Profile"
          :value="formatCount(overview.entities.profiles)"
          :hint="`${formatCount(overview.entities.lecturers)} Dozierende`"
        />
        <FinanceKpi
          tone="peach"
          label="Offene Support-Tickets"
          :value="formatCount(overview.entities.support_tickets_open)"
          :hint="`${formatCount(overview.entities.jobs_published)} veröffentlichte Aufträge`"
        />
      </section>

      <section aria-label="Speicherverteilung" class="grid min-w-0 gap-4 lg:grid-cols-2">
        <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid min-w-0 gap-4' }">
          <header class="flex items-center gap-2.5">
            <UIcon name="i-lucide-hard-drive" class="size-5 shrink-0 text-tone" aria-hidden="true" />
            <div class="min-w-0">
              <h3 class="font-display text-lg font-semibold tracking-tight">Speicher nach Dokumenttyp</h3>
              <p class="text-sm text-muted-foreground">Aktuelles Datenvolumen in Bytes je Kategorie.</p>
            </div>
          </header>
          <p v-if="!donutEntries.length" class="text-sm text-muted-foreground">Keine Dokumente vorhanden.</p>
          <FinanceDonut
            v-else
            label="Speichervolumen nach Dokumenttyp"
            :entries="donutEntries"
            :format="formatBytes"
          />
        </UCard>

        <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4' }">
          <header class="space-y-0.5">
            <h3 class="font-display text-lg font-semibold tracking-tight">Dokumente nach Prüfstatus</h3>
            <p class="text-sm text-muted-foreground">
              {{ formatCount(overview.storage.clean_documents) }} geprüft ·
              {{ formatCount(overview.storage.pending_documents) }} in Quarantäne oder Prüfung
            </p>
          </header>
          <p v-if="!statusLabels.length" class="text-sm text-muted-foreground">
            Keine Statusdaten vorhanden.
          </p>
          <FinanceBarChart
            v-else
            label="Dokumentanzahl nach Prüfstatus"
            :labels="statusLabels"
            :series="statusSeries"
            :format="formatCount"
          />
        </UCard>
      </section>

      <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid min-w-0 gap-4' }">
        <header class="flex flex-wrap items-baseline justify-between gap-2">
          <div class="space-y-0.5">
            <h3 class="font-display text-lg font-semibold tracking-tight">Speicheraufschlüsselung</h3>
            <p class="text-sm text-muted-foreground">
              Aggregierte Dokumenttypen inklusive Dateigröße und Anteil am Gesamtvolumen.
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <UBadge color="neutral" variant="outline" class="tabular-nums">
              Versionen: {{ formatCount(overview.storage.version_count) }} ·
              {{ formatBytes(overview.storage.version_bytes) }}
            </UBadge>
            <UButton
              v-if="kindRows.length"
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-download"
              class="rounded-full"
              @click="exportStorageCsv"
            >
              CSV exportieren
            </UButton>
          </div>
        </header>
        <UTable
          :data="kindRows"
          :columns="storageColumns"
          :sorting="storageSorting"
          :manual-sorting="true"
          caption="Speicheraufschlüsselung nach Dokumenttyp"
          :get-row-id="(row) => row.kind"
          :ui="tableUi"
        >
          <template #label-header>
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              class="min-h-8 px-2"
              @click="toggleStorageSort('label')"
            >
              Dokumenttyp{{ storageSortKey === 'label' ? (storageSortDir === 'asc' ? ' ↑' : ' ↓') : '' }}
            </UButton>
          </template>
          <template #document_count-header>
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              class="min-h-8 px-2"
              @click="toggleStorageSort('document_count')"
            >
              Anzahl{{ storageSortKey === 'document_count' ? (storageSortDir === 'asc' ? ' ↑' : ' ↓') : '' }}
            </UButton>
          </template>
          <template #total_bytes-header>
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              class="min-h-8 px-2"
              @click="toggleStorageSort('total_bytes')"
            >
              Volumen{{ storageSortKey === 'total_bytes' ? (storageSortDir === 'asc' ? ' ↑' : ' ↓') : '' }}
            </UButton>
          </template>
          <template #share-header>
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              class="min-h-8 px-2"
              @click="toggleStorageSort('share')"
            >
              Anteil{{ storageSortKey === 'share' ? (storageSortDir === 'asc' ? ' ↑' : ' ↓') : '' }}
            </UButton>
          </template>
          <template #document_count-cell="{ row }">
            {{ formatCount(row.original.document_count) }}
          </template>
          <template #total_bytes-cell="{ row }">
            {{ formatBytes(row.original.total_bytes) }}
          </template>
          <template #share-cell="{ row }">
            {{ row.original.share.toLocaleString('de-DE', { maximumFractionDigits: 1 }) }} %
          </template>
          <template #empty>Noch keine Dateien im Speicher erfasst.</template>
        </UTable>
      </UCard>

      <section aria-label="Mail-Zustand und Aktivitätsprotokoll" class="grid min-w-0 gap-4 md:grid-cols-2">
        <UCard :class="portalCardClass({ accent: 'yellow' })" :ui="{ body: 'grid min-w-0 gap-4' }">
          <header class="flex items-start justify-between gap-3">
            <div class="flex min-w-0 items-start gap-2.5">
              <UIcon
                name="i-lucide-mail-warning"
                class="mt-0.5 size-5 shrink-0 text-tone"
                aria-hidden="true"
              />
              <div class="min-w-0">
                <h3 class="font-display text-lg font-semibold tracking-tight">Mail-Zustand</h3>
                <p class="text-sm text-muted-foreground">Aktuelle Auslieferungswarteschlange.</p>
              </div>
            </div>
            <UBadge :color="overview.mail_queue.failed > 0 ? 'warning' : 'success'" variant="subtle">
              {{ overview.mail_queue.failed > 0 ? 'Prüfung nötig' : 'Unauffällig' }}
            </UBadge>
          </header>
          <div class="grid gap-3 sm:grid-cols-2">
            <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
              <p class="text-xs text-muted-foreground">Ausstehend</p>
              <p class="font-display text-xl font-semibold tabular-nums">
                {{ formatCount(overview.mail_queue.pending) }}
              </p>
            </div>
            <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
              <p class="text-xs text-muted-foreground">Fehlgeschlagen / unsicher</p>
              <p class="font-display text-xl font-semibold tabular-nums">
                {{ formatCount(overview.mail_queue.failed) }}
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
              <p class="text-sm text-muted-foreground">Gesamtanzahl erfasster Audit-Ereignisse.</p>
            </div>
          </header>
          <div class="grid gap-3 sm:grid-cols-2">
            <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
              <p class="text-xs text-muted-foreground">Ereignisse gesamt</p>
              <p class="font-display text-xl font-semibold tabular-nums">
                {{ formatCount(overview.audit.events_total) }}
              </p>
            </div>
            <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
              <p class="text-xs text-muted-foreground">Letztes Ereignis</p>
              <p class="text-sm font-medium tabular-nums">
                {{ formatDateTime(overview.audit.latest_event_at) }}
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

      <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-4' }">
        <header class="flex flex-wrap items-start justify-between gap-3">
          <div class="flex min-w-0 items-start gap-2.5">
            <UIcon name="i-lucide-server-cog" class="mt-0.5 size-5 shrink-0 text-tone" aria-hidden="true" />
            <div class="min-w-0">
              <h3 class="font-display text-lg font-semibold tracking-tight">Release & Laufzeit</h3>
              <p class="text-sm text-muted-foreground">
                Versionsstand, Lizenzbindung und Hinweise zum sicheren Betrieb.
              </p>
            </div>
          </div>
          <div class="flex flex-wrap gap-2">
            <UBadge
              color="neutral"
              variant="subtle"
              class="bg-tone/15 text-tone ring-1 ring-inset ring-tone/30"
            >
              {{ editionLabel(overview.installation.edition) }}
            </UBadge>
            <UBadge
              :color="overview.installation.lms_enabled ? 'success' : 'neutral'"
              :variant="overview.installation.lms_enabled ? 'subtle' : 'outline'"
            >
              {{ overview.installation.lms_enabled ? 'LMS aktiv' : 'LMS deaktiviert' }}
            </UBadge>
            <UBadge v-if="hasReleaseDrift" color="warning" variant="subtle">Release-Abweichung</UBadge>
            <UBadge
              v-else-if="overview.installation.installed_release && overview.installation.licensed_release"
              color="success"
              variant="subtle"
            >
              Releases synchron
            </UBadge>
          </div>
        </header>

        <dl class="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-5">
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Installiertes Release</dt>
            <dd class="mt-0.5 flex flex-wrap items-center gap-1.5 font-mono text-sm font-medium">
              <span :title="overview.installation.installed_release ?? undefined">
                {{ shortCommit(overview.installation.installed_release) }}
              </span>
              <UButton
                v-if="overview.installation.installed_release"
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                class="size-9 min-h-0 rounded-full"
                :icon="copiedKey === 'installed' ? 'i-lucide-check' : 'i-lucide-copy'"
                aria-label="Installiertes Release kopieren"
                @click="copyField('installed', overview.installation.installed_release)"
              />
            </dd>
          </div>
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Lizenziertes Release</dt>
            <dd class="mt-0.5 flex flex-wrap items-center gap-1.5 font-mono text-sm font-medium">
              <span :title="overview.installation.licensed_release ?? undefined">
                {{ shortCommit(overview.installation.licensed_release) }}
              </span>
              <UButton
                v-if="overview.installation.licensed_release"
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                class="size-9 min-h-0 rounded-full"
                :icon="copiedKey === 'licensed' ? 'i-lucide-check' : 'i-lucide-copy'"
                aria-label="Lizenziertes Release kopieren"
                @click="copyField('licensed', overview.installation.licensed_release)"
              />
            </dd>
          </div>
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Serverzeit</dt>
            <dd class="mt-0.5 font-medium tabular-nums">
              {{ formatDateTime(overview.installation.server_time) }}
            </dd>
          </div>
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Updater-Dienst</dt>
            <dd class="mt-0.5 flex flex-wrap items-center gap-1.5 font-mono text-xs font-medium break-all">
              <span>{{ overview.runtime_guidance.updater_unit }}</span>
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                class="size-9 min-h-0 shrink-0 rounded-full"
                :icon="copiedKey === 'updater' ? 'i-lucide-check' : 'i-lucide-copy'"
                aria-label="Updater-Dienst kopieren"
                @click="copyField('updater', overview.runtime_guidance.updater_unit)"
              />
            </dd>
          </div>
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Sicherungsmodus</dt>
            <dd class="mt-0.5 font-mono text-xs font-medium break-all">
              {{ overview.runtime_guidance.backup_mode }}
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
            @click="runHealthProbe('live')"
          >
            {{
              probingTarget === 'live'
                ? 'Prüfe …'
                : `Live-Probe (${overview.runtime_guidance.health_live_path})`
            }}
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-activity"
            class="rounded-full"
            :disabled="Boolean(probingTarget)"
            @click="runHealthProbe('ready')"
          >
            {{
              probingTarget === 'ready'
                ? 'Prüfe …'
                : `Ready-Probe (${overview.runtime_guidance.health_ready_path})`
            }}
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            :icon="copiedKey === 'health_live' ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="copyField('health_live', overview.runtime_guidance.health_live_path)"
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
            @click="copyField('health_ready', overview.runtime_guidance.health_ready_path)"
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
            <code class="font-mono text-xs">{{ overview.runtime_guidance.updater_unit }}</code>
            (Sicherungsmodus:
            <code class="font-mono text-xs">{{ overview.runtime_guidance.backup_mode }}</code>). Vor jedem
            Upgrade sollten PostgreSQL-Datenbank und Dateispeicher gemeinsam gesichert werden. Die laufende
            Dienstverfügbarkeit kann über
            <code class="font-mono text-xs">{{ overview.runtime_guidance.health_live_path }}</code>
            und
            <code class="font-mono text-xs">{{ overview.runtime_guidance.health_ready_path }}</code>
            überwacht werden. Es werden keine Geheimnisse oder Zugangsdaten angezeigt.
          </template>
        </UAlert>
      </UCard>

      <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4' }">
        <header class="space-y-0.5">
          <h3 class="font-display text-lg font-semibold tracking-tight">Aktive Plattformdaten</h3>
          <p class="text-sm text-muted-foreground">
            Aggregierte Bestandszahlen ohne personenbezogene Details.
          </p>
        </header>
        <dl class="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-4">
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Unternehmen</dt>
            <dd class="mt-0.5 font-display text-lg font-semibold tabular-nums">
              {{ formatCount(overview.entities.organisations) }}
            </dd>
          </div>
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Kursvorlagen</dt>
            <dd class="mt-0.5 font-display text-lg font-semibold tabular-nums">
              {{ formatCount(overview.entities.course_templates) }}
            </dd>
          </div>
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Aktive Kurse</dt>
            <dd class="mt-0.5 font-display text-lg font-semibold tabular-nums">
              {{ formatCount(overview.entities.course_runs) }}
            </dd>
          </div>
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Besetzte Aufträge</dt>
            <dd class="mt-0.5 font-display text-lg font-semibold tabular-nums">
              {{ formatCount(overview.entities.jobs_filled) }}
            </dd>
          </div>
        </dl>
      </UCard>
    </template>
  </div>
</template>
