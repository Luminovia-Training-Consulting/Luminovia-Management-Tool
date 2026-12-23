<script setup lang="ts">
import { shallowRef } from 'vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readProfileRoles } from '~/lib/profile'
import { lmsAvailable } from '~/lib/course-workspace'
import { lessonPage, allowedScopes, type LessonCursor, type LessonLogScope } from '~/lib/course-log'
import { states } from '~/lib/session-delivery'
import { csvText } from '~/lib/finance-csv'
import { saveBlob } from '~/lib/document-download'
import { deliveryPageSchema } from '~/lib/session-delivery'
import { courseTime } from '~/lib/course-library'
import ExportButton from '~/components/atoms/ExportButton.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ evidence: boolean; run?: string }>()
const { permissions } = usePortalAuth()
const labels = { management: 'Verwaltung', own: 'Mein Unterricht', customer: 'Firma' }
const filter = shallowRef<{ scope?: LessonLogScope; cursors: LessonCursor[] }>({ cursors: [] })
const { value, status, reload, transfer, transferError, busy } = useCourseQuery(
  () => JSON.stringify(filter.value),
  async (ctx) => {
    if (!props.evidence && !(await lmsAvailable(ctx))) return null
    const roles = await readProfileRoles(ctx.client, ctx.session, ctx.signal)
    const scopes = allowedScopes(roles, permissions.value, props.evidence)
    const scope = filter.value.scope ?? scopes[0]
    if (!scope || !scopes.includes(scope)) throw new Error('denied')
    const page = await lessonPage(ctx, props.evidence, scope, filter.value.cursors.at(-1), props.run)
    return { scopes, scope, ...page }
  },
)
function statusBadgeVariant(row: { status?: string; signed?: unknown }) {
  if ('status' in row && row.status) {
    if (row.status === 'confirmed') return 'success'
    if (row.status === 'disputed' || row.status === 'missing' || row.status === 'correction_requested')
      return 'destructive'
    return 'warning'
  }
  return row.signed ? 'success' : 'warning'
}
function exportPage() {
  void transfer(async (ctx, current) => {
    if (!current || !props.evidence) return
    const data = deliveryPageSchema.parse(
      await lessonPage(ctx, true, current.scope, filter.value.cursors.at(-1)),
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
  <AsyncState v-if="value === undefined" :state="status" @retry="reload" />
  <AsyncState v-else-if="!value" state="empty" message="Das Klassenbuch erfordert ein aktives LMS." />
  <template v-else>
    <div
      v-if="value.scopes.length > 1"
      class="inline-flex max-w-full flex-wrap items-center gap-1.5 justify-self-start rounded-2xl border border-hairline/80 bg-surface-muted/50 p-1.5"
    >
      <Button
        v-for="scope in value.scopes"
        :key="scope"
        shape="pill"
        size="sm"
        :variant="scope === value.scope ? 'default' : 'ghost'"
        :aria-pressed="scope === value.scope"
        @click="filter = { scope, cursors: [] }"
        >{{ labels[scope] }}</Button
      >
    </div>
    <AsyncState v-if="!value.items.length" state="empty" />
    <Card
      v-else
      :accent="evidence ? 'mint' : 'peach'"
      class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0"
    >
      <NuxtLink
        v-for="row in value.items"
        :key="row.session_id"
        :to="{ path: '/delivery', query: evidence ? { session: row.session_id } : { log: row.session_id } }"
        class="list-row-virtual flex flex-wrap items-center justify-between gap-2 px-5 py-4 text-sm transition-colors hover:bg-surface-muted/60 hover:text-primary"
      >
        <div class="min-w-0 wrap-anywhere">
          <h3 class="font-semibold">{{ row.title }}</h3>
          <p class="text-muted-foreground tabular-nums">
            {{ row.lecturer_name }} · {{ courseTime(row.scheduled_start, row.time_zone) }} ·
            {{ row.time_zone }}
          </p>
        </div>
        <Badge :variant="statusBadgeVariant(row)">{{
          'status' in row ? states[row.status] : row.signed ? 'Signiert' : 'Offen'
        }}</Badge>
      </NuxtLink></Card
    >
    <ExportButton
      v-if="evidence && value.items.length"
      format="csv"
      class="justify-self-start rounded-full"
      :disabled="busy"
      @click="exportPage"
      >Aktuelle Seite als CSV</ExportButton
    >
    <Alert v-if="transferError" tone="destructive">{{ transferError }}</Alert>
    <nav
      v-if="value.has_more || filter.cursors.length"
      class="flex items-center justify-between gap-2"
      aria-label="Terminseiten"
    >
      <Button variant="outline" shape="pill" :disabled="!filter.cursors.length" @click="page(false)"
        >Zurück</Button
      >
      <span class="text-sm font-medium text-muted-foreground tabular-nums"
        >Seite {{ filter.cursors.length + 1 }}</span
      >
      <Button variant="outline" shape="pill" :disabled="!value.has_more" @click="page(true)">Weiter</Button>
    </nav>
  </template>
</template>
