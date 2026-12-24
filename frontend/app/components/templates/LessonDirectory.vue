<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { lessonPage, allowedScopes, type LessonCursor, type LessonLogScope } from '~/lib/course-log'
import { deliveryPageSchema, recordEvidence, states, type DeliverySession } from '~/lib/session-delivery'
import { csvText } from '~/lib/finance-csv'
import { saveBlob } from '~/lib/document-download'
import { courseTime } from '~/lib/course-library'
import { invalidatePortalQueries } from '~/lib/query-client'
import { portalCardClass } from '~/lib/tones'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ evidence: boolean; run?: string }>()
const client = usePortal()
const { capabilities } = useInstallation()
const { session, permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded, error: rolesError, retry: retryRoles } = useSessionRoles()
const labels = { management: 'Verwaltung', own: 'Mein Unterricht', customer: 'Firma' }
const filter = shallowRef<{ scope?: LessonLogScope; cursors: LessonCursor[] }>({ cursors: [] })
const search = ref('')
const statusFilter = ref('all')
const bulkMode = ref(false)
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const bulkBusy = ref(false)
const bulkNotice = ref('')
const bulkError = ref('')
let bulkController: AbortController | undefined
onScopeDispose(() => bulkController?.abort())

const { value, status, reload, transfer, transferError, busy } = useCourseQuery(
  () =>
    rolesLoaded.value && (props.evidence || capabilities.value !== undefined)
      ? JSON.stringify([filter.value, props.evidence, props.run ?? '', capabilities.value?.lms ?? false])
      : '',
  async (ctx) => {
    if (!props.evidence && !capabilities.value?.lms) return null
    const scopes = allowedScopes(roles.value, permissions.value, props.evidence)
    const scope = filter.value.scope ?? scopes[0]
    if (!scope || !scopes.includes(scope)) throw new Error('denied')
    const page = await lessonPage(ctx, props.evidence, scope, filter.value.cursors.at(-1), props.run)
    return { scopes, scope, ...page }
  },
  { cacheKey: 'course:lesson-directory' },
)

watch(
  () => [props.evidence, props.run, filter.value.scope],
  () => {
    bulkMode.value = false
    selectedIds.value = new Set()
    bulkNotice.value = ''
    bulkError.value = ''
    statusFilter.value = 'all'
  },
)

watch(bulkMode, (enabled) => {
  if (!enabled) selectedIds.value = new Set()
})

const filteredItems = computed(() => {
  const items = value.value?.items ?? []
  const needle = search.value.trim().toLocaleLowerCase('de')
  return items.filter((row) => {
    if (props.evidence && 'status' in row) {
      if (statusFilter.value !== 'all' && row.status !== statusFilter.value) return false
    } else if (!props.evidence && 'signed' in row) {
      if (statusFilter.value === 'signed' && !row.signed) return false
      if (statusFilter.value === 'open' && row.signed) return false
    }
    if (!needle) return true
    return [row.title, row.lecturer_name, 'signed' in row ? (row.signed?.topic ?? '') : ''].some((text) =>
      text.toLocaleLowerCase('de').includes(needle),
    )
  })
})

function isConfirmableEvidence(row: (typeof filteredItems.value)[number]): row is DeliverySession {
  return props.evidence && 'can_review' in row && row.can_review && row.status === 'submitted'
}
const confirmableItems = computed(() => filteredItems.value.filter(isConfirmableEvidence))
const selectedConfirmableItems = computed(() =>
  confirmableItems.value.filter((item) => selectedIds.value.has(item.session_id)),
)

function toggleSelect(sessionId: string) {
  const next = new Set(selectedIds.value)
  if (next.has(sessionId)) next.delete(sessionId)
  else next.add(sessionId)
  selectedIds.value = next
}
function selectAllConfirmable() {
  selectedIds.value = new Set(confirmableItems.value.map((item) => item.session_id))
}
async function bulkConfirmEvidence() {
  const targets = selectedConfirmableItems.value
  const actor = session.value
  if (!client || !actor || bulkBusy.value || !targets.length) return
  bulkController?.abort()
  const controller = new AbortController()
  bulkController = controller
  bulkBusy.value = true
  bulkNotice.value = ''
  bulkError.value = ''
  let ok = 0
  let failed = 0
  try {
    for (const item of targets) {
      if (controller.signal.aborted) return
      try {
        await recordEvidence({ client, session: actor, signal: controller.signal }, item, {
          kind: 'confirm',
          note: '',
        })
        ok++
      } catch {
        if (controller.signal.aborted) return
        failed++
      }
    }
    if (controller.signal.aborted) return
    selectedIds.value = new Set()
    if (failed === 0) {
      bulkNotice.value = `${ok} ${ok === 1 ? 'Nachweis' : 'Nachweise'} bestätigt.`
      bulkMode.value = false
    } else {
      bulkError.value = `${ok} bestätigt, ${failed} fehlgeschlagen.`
    }
    if (ok > 0) {
      invalidatePortalQueries('cq:')
      invalidatePortalQueries('course-')
      reload()
    }
  } finally {
    if (bulkController === controller) {
      bulkController = undefined
      bulkBusy.value = false
    }
  }
}

const statusFilterItems = computed(() =>
  props.evidence
    ? [
        { label: 'Alle Status', value: 'all' },
        ...Object.entries(states).map(([value, label]) => ({ label, value })),
      ]
    : [
        { label: 'Alle Status', value: 'all' },
        { label: 'Signiert', value: 'signed' },
        { label: 'Offen', value: 'open' },
      ],
)

function statusBadgeColor(row: { status?: string; signed?: unknown }) {
  if ('status' in row && row.status) {
    if (row.status === 'confirmed') return 'success' as const
    if (row.status === 'disputed' || row.status === 'missing' || row.status === 'correction_requested')
      return 'error' as const
    return 'warning' as const
  }
  return row.signed ? ('success' as const) : ('warning' as const)
}
function exportPage() {
  void transfer(async (ctx, current) => {
    if (!current) return
    if (props.evidence) {
      const data = deliveryPageSchema.parse(
        await lessonPage(ctx, true, current.scope, filter.value.cursors.at(-1), props.run),
      )
      const rows = [
        [
          'Kurs',
          'Lehrkraft',
          'Geplanter Beginn',
          'Geplantes Ende',
          'Geplante Zeitzone',
          'Geplante Minuten',
          'Beginn',
          'Ende',
          'Zeitzone',
          'Minuten',
          'Ergebnis',
          'Status',
          'Version',
        ],
        ...data.items.map((item) => [
          item.title,
          item.lecturer_name,
          item.scheduled_start,
          item.scheduled_end,
          item.time_zone,
          item.scheduled_minutes,
          item.submission?.actual_start,
          item.submission?.actual_end,
          item.submission?.time_zone,
          item.submission ? item.actual_minutes : null,
          item.submission?.outcome,
          item.status,
          item.submission?.revision,
        ]),
      ]
      ctx.signal.throwIfAborted()
      saveBlob(
        new Blob([csvText(rows)], { type: 'text/csv;charset=utf-8' }),
        'leistungsnachweise-' + current.scope + '.csv',
      )
      return
    }
    const rows = [
      [
        'Kurs',
        'Lehrkraft',
        'Geplanter Beginn',
        'Geplantes Ende',
        'Zeitzone',
        'Status',
        'Thema',
        'Version',
        'Termin-ID',
      ],
      ...filteredItems.value.map((item) => {
        const signed = 'signed' in item ? item.signed : null
        return [
          item.title,
          item.lecturer_name,
          item.scheduled_start,
          item.scheduled_end,
          item.time_zone,
          signed ? 'Signiert' : 'Offen',
          signed?.topic ?? '',
          signed?.revision ?? '',
          item.session_id,
        ]
      }),
    ]
    ctx.signal.throwIfAborted()
    saveBlob(
      new Blob([csvText(rows)], { type: 'text/csv;charset=utf-8' }),
      'klassenbuch-' + current.scope + '.csv',
    )
  })
}
function page(next: boolean) {
  const last = value.value?.items.at(-1)
  const cursors = filter.value.cursors
  filter.value = {
    scope: value.value?.scope,
    cursors:
      next && last
        ? [...cursors, { session_id: last.session_id, scheduled_start: last.scheduled_start }]
        : cursors.slice(0, -1),
  }
}
</script>
<template>
  <AsyncState v-if="rolesError" :state="rolesError" @retry="retryRoles" />
  <AsyncState v-else-if="!rolesLoaded || value === undefined" :state="status" @retry="reload" />
  <AsyncState v-else-if="!value" state="empty" message="Das Klassenbuch erfordert ein aktives LMS." />
  <template v-else>
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div
        v-if="value.scopes.length > 1"
        class="inline-flex max-w-full flex-wrap items-center gap-1.5 rounded-2xl border border-hairline/80 bg-surface-muted/50 p-1.5"
      >
        <UButton
          v-for="scope in value.scopes"
          :key="scope"
          size="sm"
          class="rounded-full"
          :color="scope === value.scope ? 'primary' : 'neutral'"
          :variant="scope === value.scope ? 'solid' : 'ghost'"
          :aria-pressed="scope === value.scope"
          @click="filter = { scope, cursors: [] }"
          >{{ labels[scope] }}</UButton
        >
      </div>
      <UButton
        v-if="confirmableItems.length"
        type="button"
        size="sm"
        :color="bulkMode ? 'primary' : 'neutral'"
        :variant="bulkMode ? 'solid' : 'outline'"
        :class="
          bulkMode
            ? 'rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110'
            : 'rounded-full'
        "
        :disabled="bulkBusy"
        :aria-pressed="bulkMode"
        @click="bulkMode = !bulkMode"
      >
        Mehrfachauswahl
      </UButton>
    </div>
    <div class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto]">
      <SearchField v-model="search" label="Einträge durchsuchen" placeholder="Kurs oder Lehrkraft suchen" />
      <USelect
        :model-value="statusFilter"
        :items="statusFilterItems"
        value-key="value"
        label-key="label"
        aria-label="Status filtern"
        @update:model-value="statusFilter = String($event ?? 'all')"
      />
    </div>
    <UAlert v-if="bulkNotice" color="success" variant="subtle" role="status" :description="bulkNotice" />
    <UAlert v-if="bulkError" color="warning" variant="subtle" role="status" :description="bulkError" />
    <div
      v-if="bulkMode && confirmableItems.length"
      role="region"
      aria-label="Mehrfachauswahl für Leistungsnachweise"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-primary/30 bg-surface-muted/40 px-3 py-2 text-sm"
    >
      <span class="font-semibold tabular-nums">{{ selectedConfirmableItems.length }} ausgewählt</span>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="selectAllConfirmable"
        >
          Alle auswählen
        </UButton>
        <UButton
          color="primary"
          variant="solid"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy || !selectedConfirmableItems.length"
          @click="bulkConfirmEvidence"
        >
          {{ bulkBusy ? 'Wird bestätigt …' : `Bestätigen (${selectedConfirmableItems.length})` }}
        </UButton>
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy || !selectedIds.size"
          @click="selectedIds = new Set()"
        >
          Auswahl leeren
        </UButton>
      </div>
    </div>
    <AsyncState v-if="!filteredItems.length" state="empty" />
    <UCard
      v-else
      :class="[portalCardClass({ accent: evidence ? 'mint' : 'peach' }), 'overflow-hidden rounded-2xl']"
      :ui="{ body: 'divide-y divide-hairline/80 p-0 sm:p-0' }"
    >
      <div
        v-for="row in filteredItems"
        :key="row.session_id"
        class="list-row-virtual flex items-center gap-3 px-5 py-4 text-sm transition-colors hover:bg-surface-muted/60"
      >
        <UCheckbox
          v-if="bulkMode && isConfirmableEvidence(row)"
          :model-value="selectedIds.has(row.session_id)"
          :disabled="bulkBusy"
          :aria-label="`${row.title} auswählen`"
          class="shrink-0"
          @update:model-value="toggleSelect(row.session_id)"
        />
        <NuxtLink
          :to="{ path: '/delivery', query: evidence ? { session: row.session_id } : { log: row.session_id } }"
          class="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-2 hover:text-primary"
        >
          <div class="min-w-0 wrap-anywhere">
            <h3 class="font-semibold">{{ row.title }}</h3>
            <p class="text-muted-foreground tabular-nums">
              {{ row.lecturer_name }} · {{ courseTime(row.scheduled_start, row.time_zone) }} ·
              {{ row.time_zone }}
            </p>
          </div>
          <UBadge :color="statusBadgeColor(row)" variant="subtle">{{
            'status' in row ? states[row.status] : row.signed ? 'Signiert' : 'Offen'
          }}</UBadge>
        </NuxtLink>
      </div>
    </UCard>
    <ExportButton
      v-if="filteredItems.length"
      format="csv"
      class="justify-self-start rounded-full"
      :disabled="busy"
      @click="exportPage"
      >Aktuelle Seite als CSV</ExportButton
    >
    <UAlert v-if="transferError" color="error" variant="subtle" role="alert" :description="transferError" />
    <nav
      v-if="value.has_more || filter.cursors.length"
      class="flex items-center justify-between gap-2"
      aria-label="Terminseiten"
    >
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="!filter.cursors.length"
        @click="page(false)"
        >Zurück</UButton
      >
      <span class="text-sm font-medium text-muted-foreground tabular-nums"
        >Seite {{ filter.cursors.length + 1 }}</span
      >
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="!value.has_more"
        @click="page(true)"
        >Weiter</UButton
      >
    </nav>
  </template>
</template>
