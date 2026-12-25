<script setup lang="ts">
import { onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AdminPlatformSystemRuntimeCard from '~/components/organisms/AdminPlatformSystemRuntimeCard.vue'
import AdminPlatformSystemStorageCard from '~/components/organisms/AdminPlatformSystemStorageCard.vue'
import AdminPlatformSystemSummaryCards from '~/components/organisms/AdminPlatformSystemSummaryCards.vue'
import {
  formatSystemCount,
  useAdminPlatformSystem,
  type HealthProbeResult,
} from '~/composables/admin/useAdminPlatformSystem'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { abortSignalAny, abortSignalTimeout } from '~/lib/abort-signal'
import { activeAdmin, adminFailure } from '~/lib/admin'
import { formatBytes, readPlatformSystemOverview, type PlatformSystemOverview } from '~/lib/platform-system'

const client = usePortal()
const { session, permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded, error: rolesError, retry: retryRoles } = useSessionRoles()

const overview = shallowRef<PlatformSystemOverview>()
const loading = ref(false)
const failure = ref<'denied' | 'unavailable'>()
const retryTick = ref(0)
const probingTarget = ref<'live' | 'ready'>()
const probeResults = shallowRef<Partial<Record<'live' | 'ready', HealthProbeResult>>>({})

const {
  copiedKey,
  storageSortKey,
  storageSortDir,
  copyField,
  toggleStorageSort,
  hasReleaseDrift,
  donutEntries,
  statusLabels,
  statusSeries,
  kindRows,
  storageSorting,
  exportStorageCsv,
  exportDiagnosticsJson,
} = useAdminPlatformSystem(overview)

let controller: AbortController | undefined
let probeController: AbortController | undefined
onBeforeUnmount(() => {
  controller?.abort()
  probeController?.abort()
})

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
      signal: abortSignalAny([current.signal, abortSignalTimeout(10_000)]),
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
          :value="formatSystemCount(overview.storage.total_documents)"
          :hint="`${formatSystemCount(overview.storage.active_documents)} aktiv · ${formatSystemCount(overview.storage.archived_documents)} archiviert`"
        />
        <FinanceKpi
          tone="blue"
          label="Speicherbelegung"
          :value="formatBytes(overview.storage.total_bytes)"
          :hint="`${formatSystemCount(overview.storage.version_count)} Versionen (${formatBytes(overview.storage.version_bytes)})`"
        />
        <FinanceKpi
          tone="mint"
          label="Aktive Profile"
          :value="formatSystemCount(overview.entities.profiles)"
          :hint="`${formatSystemCount(overview.entities.lecturers)} Dozierende`"
        />
        <FinanceKpi
          tone="peach"
          label="Offene Support-Tickets"
          :value="formatSystemCount(overview.entities.support_tickets_open)"
          :hint="`${formatSystemCount(overview.entities.jobs_published)} veröffentlichte Aufträge`"
        />
      </section>

      <AdminPlatformSystemStorageCard
        :storage="overview.storage"
        :donut-entries="donutEntries"
        :status-labels="statusLabels"
        :status-series="statusSeries"
        :kind-rows="kindRows"
        :storage-sort-key="storageSortKey"
        :storage-sort-dir="storageSortDir"
        :storage-sorting="storageSorting"
        @toggle-sort="toggleStorageSort"
        @export-csv="exportStorageCsv"
      />

      <AdminPlatformSystemSummaryCards
        :mail-queue="overview.mail_queue"
        :audit="overview.audit"
        :entities="overview.entities"
      >
        <AdminPlatformSystemRuntimeCard
          :installation="overview.installation"
          :runtime-guidance="overview.runtime_guidance"
          :has-release-drift="hasReleaseDrift"
          :copied-key="copiedKey"
          :probing-target="probingTarget"
          :probe-results="probeResults"
          @copy-field="copyField"
          @run-probe="runHealthProbe"
        />
      </AdminPlatformSystemSummaryCards>
    </template>
  </div>
</template>
