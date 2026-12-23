<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { ArrowRight, HardDrive, MailWarning, RefreshCw, ScrollText, ServerCog } from 'lucide-vue-next'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '~/components/atoms/FinanceDonut.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import DataTable from '~/components/ui/DataTable.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { activeAdmin, adminFailure } from '~/lib/admin'
import {
  documentKindLabel,
  documentStatusLabel,
  editionLabel,
  formatBytes,
  readPlatformSystemOverview,
  type PlatformSystemOverview,
} from '~/lib/platform-system'

const client = usePortal()
const { session, permissions } = usePortalAuth()

const overview = shallowRef<PlatformSystemOverview>()
const loading = ref(false)
const failure = ref<'denied' | 'unavailable'>()
const retryTick = ref(0)

let controller: AbortController | undefined
onBeforeUnmount(() => controller?.abort())

async function load() {
  controller?.abort()
  const current = new AbortController()
  controller = current
  loading.value = true
  failure.value = undefined
  try {
    if (!client || !session.value) throw new Error('denied')
    const active = await activeAdmin({
      client,
      session: session.value,
      permissions: permissions.value,
      signal: current.signal,
    })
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
    if (!current.signal.aborted) loading.value = false
  }
}

watch(
  [session, permissions, retryTick],
  () => {
    void load()
  },
  { immediate: true },
)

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
  return (overview.value?.storage.by_kind ?? []).map((entry) => ({
    ...entry,
    label: documentKindLabel(entry.kind),
    share: totalBytes > 0 ? Math.round((entry.total_bytes / totalBytes) * 1000) / 10 : 0,
  }))
})

const formatDateTime = (value: string | null) =>
  value ? new Date(value).toLocaleString('de-DE') : 'Noch keine Einträge'

const shortCommit = (value: string | null) => (value ? value.slice(0, 12) : 'Nicht gesetzt')
const formatCount = (value: number) => value.toLocaleString('de-DE')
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
        <Button type="button" variant="outline" shape="pill" :disabled="loading" @click="retryTick++">
          <RefreshCw class="size-4" aria-hidden="true" />
          Aktualisieren
        </Button>
      </template>
    </PageHeader>

    <AsyncState v-if="failure" :state="failure" @retry="retryTick++" />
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
        <Card accent="blue" class="grid min-w-0 gap-4 rounded-2xl p-5">
          <header class="flex items-center gap-2.5">
            <HardDrive class="size-5 shrink-0 text-tone" aria-hidden="true" />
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
        </Card>

        <Card accent="mint" class="grid min-w-0 gap-4 rounded-2xl p-5">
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
        </Card>
      </section>

      <Card accent="blue" class="grid min-w-0 gap-4 rounded-2xl p-5">
        <header class="flex flex-wrap items-baseline justify-between gap-2">
          <div class="space-y-0.5">
            <h3 class="font-display text-lg font-semibold tracking-tight">Speicheraufschlüsselung</h3>
            <p class="text-sm text-muted-foreground">
              Aggregierte Dokumenttypen inklusive Dateigröße und Anteil am Gesamtvolumen.
            </p>
          </div>
          <Badge variant="neutral" class="tabular-nums">
            Versionen: {{ formatCount(overview.storage.version_count) }} ·
            {{ formatBytes(overview.storage.version_bytes) }}
          </Badge>
        </header>
        <p v-if="!kindRows.length" class="text-sm text-muted-foreground">
          Noch keine Dateien im Speicher erfasst.
        </p>
        <DataTable v-else caption="Speicheraufschlüsselung nach Dokumenttyp">
          <thead>
            <tr>
              <th class="px-4 py-2.5">Dokumenttyp</th>
              <th class="px-4 py-2.5 text-right">Anzahl</th>
              <th class="px-4 py-2.5 text-right">Volumen</th>
              <th class="px-4 py-2.5 text-right">Anteil</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in kindRows" :key="row.kind" class="border-t border-hairline/70">
              <td class="px-4 py-2.5 font-medium">{{ row.label }}</td>
              <td class="px-4 py-2.5 text-right tabular-nums">{{ formatCount(row.document_count) }}</td>
              <td class="px-4 py-2.5 text-right tabular-nums">{{ formatBytes(row.total_bytes) }}</td>
              <td class="px-4 py-2.5 text-right tabular-nums">
                {{ row.share.toLocaleString('de-DE', { maximumFractionDigits: 1 }) }} %
              </td>
            </tr>
          </tbody>
        </DataTable>
      </Card>

      <section aria-label="Mail-Zustand und Aktivitätsprotokoll" class="grid min-w-0 gap-4 md:grid-cols-2">
        <Card accent="yellow" class="grid min-w-0 gap-4 rounded-2xl p-5">
          <header class="flex items-start justify-between gap-3">
            <div class="flex min-w-0 items-start gap-2.5">
              <MailWarning class="mt-0.5 size-5 shrink-0 text-tone" aria-hidden="true" />
              <div class="min-w-0">
                <h3 class="font-display text-lg font-semibold tracking-tight">Mail-Zustand</h3>
                <p class="text-sm text-muted-foreground">Aktuelle Auslieferungswarteschlange.</p>
              </div>
            </div>
            <Badge :variant="overview.mail_queue.failed > 0 ? 'warning' : 'success'">
              {{ overview.mail_queue.failed > 0 ? 'Prüfung nötig' : 'Unauffällig' }}
            </Badge>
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
            <Button as-child variant="outline" shape="pill" size="sm">
              <NuxtLink to="/admin/mail">
                E-Mail und Zustellung öffnen
                <ArrowRight class="size-3.5" aria-hidden="true" />
              </NuxtLink>
            </Button>
          </div>
        </Card>

        <Card accent="lilac" class="grid min-w-0 gap-4 rounded-2xl p-5">
          <header class="flex items-start gap-2.5">
            <ScrollText class="mt-0.5 size-5 shrink-0 text-tone" aria-hidden="true" />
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
            <Button as-child variant="outline" shape="pill" size="sm">
              <NuxtLink to="/admin/audit">
                Aktivitätsprotokoll öffnen
                <ArrowRight class="size-3.5" aria-hidden="true" />
              </NuxtLink>
            </Button>
          </div>
        </Card>
      </section>

      <Card accent="lilac" class="grid min-w-0 gap-4 rounded-2xl p-5">
        <header class="flex flex-wrap items-start justify-between gap-3">
          <div class="flex min-w-0 items-start gap-2.5">
            <ServerCog class="mt-0.5 size-5 shrink-0 text-tone" aria-hidden="true" />
            <div class="min-w-0">
              <h3 class="font-display text-lg font-semibold tracking-tight">Release & Laufzeit</h3>
              <p class="text-sm text-muted-foreground">
                Versionsstand, Lizenzbindung und Hinweise zum sicheren Betrieb.
              </p>
            </div>
          </div>
          <div class="flex flex-wrap gap-2">
            <Badge variant="tone">{{ editionLabel(overview.installation.edition) }}</Badge>
            <Badge :variant="overview.installation.lms_enabled ? 'success' : 'neutral'">
              {{ overview.installation.lms_enabled ? 'LMS aktiv' : 'LMS deaktiviert' }}
            </Badge>
          </div>
        </header>

        <dl class="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-4">
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Installiertes Release</dt>
            <dd
              class="mt-0.5 font-mono text-sm font-medium"
              :title="overview.installation.installed_release ?? undefined"
            >
              {{ shortCommit(overview.installation.installed_release) }}
            </dd>
          </div>
          <div class="rounded-xl border border-hairline bg-surface-muted/40 px-3.5 py-2.5">
            <dt class="text-xs text-muted-foreground">Lizenziertes Release</dt>
            <dd
              class="mt-0.5 font-mono text-sm font-medium"
              :title="overview.installation.licensed_release ?? undefined"
            >
              {{ shortCommit(overview.installation.licensed_release) }}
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
            <dd class="mt-0.5 font-mono text-xs font-medium break-all">
              {{ overview.runtime_guidance.updater_unit }}
            </dd>
          </div>
        </dl>

        <Alert tone="info">
          <p class="font-medium">Betriebs- und Sicherungshinweise</p>
          <p class="mt-1 text-muted-foreground">
            Updates erfolgen ausschließlich signiert über
            <code class="font-mono text-xs">{{ overview.runtime_guidance.updater_unit }}</code>. Vor jedem
            Upgrade sollten PostgreSQL-Datenbank und Dateispeicher gemeinsam gesichert werden. Die laufende
            Dienstverfügbarkeit kann über
            <code class="font-mono text-xs">{{ overview.runtime_guidance.health_live_path }}</code>
            und
            <code class="font-mono text-xs">{{ overview.runtime_guidance.health_ready_path }}</code>
            überwacht werden. Es werden keine Geheimnisse oder Zugangsdaten angezeigt.
          </p>
        </Alert>
      </Card>

      <Card accent="mint" class="grid min-w-0 gap-4 rounded-2xl p-5">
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
      </Card>
    </template>
  </div>
</template>
