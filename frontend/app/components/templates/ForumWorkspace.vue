<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { computed, defineAsyncComponent, nextTick, onScopeDispose, ref, shallowRef, watch } from 'vue'
import type { LocationQueryRaw } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ForumThreadList from '~/components/organisms/ForumThreadList.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import { forumAction, readForum, type ForumAction, type ForumRequest, type ForumThread } from '~/lib/forum'
import { sessionRequest } from '~/lib/order-request'
import { safeRandomUuid } from '~/lib/random-uuid'

const ForumCategories = defineAsyncComponent(() => import('~/components/organisms/ForumCategories.vue'))
const ForumReportsView = defineAsyncComponent(() => import('~/components/organisms/ForumReportsView.vue'))
const ForumThreadView = defineAsyncComponent(() => import('~/components/organisms/ForumThreadView.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const route = useRoute()
const router = useRouter()
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const data = shallowRef<Awaited<ReturnType<typeof readForum>>>()
const context = computed(() => data.value?.context)
const selected = computed(() => context.value?.selected)
const categories = computed(() => context.value?.categories.filter((c) => !c.archived) ?? [])
const retry = ref(0)
const state = ref<'loading' | 'unavailable' | 'denied'>('loading')
const search = ref('')
const category = ref('')
const title = ref('')
const message = ref('')
const quote = ref('')
const busy = ref(false)
const error = ref('')
const success = ref('')
const canDeleteThreads = ref(false)
const deleteQueue = shallowRef<ForumThread[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
const deleteSkipped = ref(0)
const actionTick = ref(0)
let advancingDelete = false
let deleteAbort = new AbortController()
let deleteAllowed: boolean | undefined
const deleteCtx = computed<DeletionContext | undefined>(() =>
  client && session.value ? { client, session: session.value, signal: deleteAbort.signal } : undefined,
)
const activeDeleteTarget = computed(() => deleteQueue.value[0])
onScopeDispose(() => deleteAbort.abort())
const text = (name: string) => (typeof route.query[name] === 'string' ? route.query[name] : '')
const compose = computed(() => 'compose' in route.query)
const reports = computed(() => route.query.reports === '1')
const archive = computed(() => route.query.archived === '1')
const directory = computed<LocationQueryRaw>(() => ({
  ...route.query,
  thread: undefined,
  compose: undefined,
  reports: undefined,
}))
function filter() {
  void router.push({
    query: { ...directory.value, q: search.value.trim() || undefined, category: category.value || undefined },
  })
}
const denied = (reason: unknown) =>
  typeof reason === 'object' &&
  reason !== null &&
  (('status' in reason && (reason.status === 403 || reason.status === 401)) ||
    ('code' in reason && reason.code === '42501'))
let request: ForumRequest | undefined
let key = ''
watch([message, quote], () => (key = ''))
watch(
  [() => session.value?.user.id, authenticated, () => JSON.stringify(permissions.value)],
  () => {
    deleteAbort.abort()
    deleteAbort = new AbortController()
    deleteAllowed = undefined
    canDeleteThreads.value = false
    deleteQueue.value = []
    deleteTotal.value = 0
    deleteDone.value = 0
    deleteSkipped.value = 0
    advancingDelete = false
    success.value = ''
  },
  { flush: 'sync' },
)
function checkDeletionAccessUpfront() {
  const ctx = deleteCtx.value
  if (!ctx || deleteAllowed !== undefined) return
  void deletionAccess(ctx)
    .then((access) => {
      if (ctx.signal.aborted) return
      const allowed = access.can_admin && access.kinds.includes('forum_thread')
      deleteAllowed = allowed
      canDeleteThreads.value = allowed
    })
    .catch(() => {
      if (!ctx.signal.aborted) {
        deleteAllowed = false
        canDeleteThreads.value = false
      }
    })
}
watch(
  [
    () => session.value?.user.id,
    authenticated,
    () => JSON.stringify(permissions.value),
    () => JSON.stringify(route.query),
    retry,
  ],
  async (_v, prev, cleanup) => {
    const actor = session.value
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    request = undefined
    const sameIdentity =
      prev &&
      prev[0] === actor?.user.id &&
      prev[1] === authenticated.value &&
      prev[2] === JSON.stringify(permissions.value)
    if (!sameIdentity) {
      data.value = undefined
      busy.value = false
    }
    state.value = 'loading'
    message.value = quote.value = title.value = error.value = ''
    search.value = text('q')
    category.value = text('category')
    if (!actor || !authenticated.value || !client) {
      data.value = undefined
      busy.value = false
      state.value = 'denied'
      return
    }
    request = (name, args = {}) => sessionRequest(client, actor, name, args, ctrl.signal)
    try {
      const value = await readForum(
        request,
        actor.user.id,
        {
          search: search.value,
          category: category.value,
          archived: archive.value,
          thread: 'thread' in route.query ? text('thread') : undefined,
          reports: reports.value,
          compose: compose.value,
        },
        { cache: true, signal: ctrl.signal },
      )
      if (ctrl.signal.aborted) return
      data.value = value
      if (value.context.moderator) checkDeletionAccessUpfront()
      if (value.context.selected) {
        category.value = value.context.selected.category_id
        title.value = value.context.selected.title
      }
      if (compose.value && !categories.value.some((c) => c.id === category.value))
        category.value = categories.value[0]?.id ?? ''
      if (route.hash.startsWith('#post-')) {
        await nextTick()
        if (!ctrl.signal.aborted) document.getElementById(route.hash.slice(1))?.scrollIntoView()
      }
    } catch (reason) {
      if (!ctrl.signal.aborted) {
        if (denied(reason)) {
          data.value = undefined
          state.value = 'denied'
        } else {
          state.value = 'unavailable'
          if (data.value) error.value = 'Aktualisierung fehlgeschlagen. Angezeigter Stand kann veraltet sein.'
        }
      }
    } finally {
      if (!ctrl.signal.aborted) busy.value = false
    }
  },
  { immediate: true, flush: 'sync' },
)
async function act(input: ForumAction) {
  const current = request
  if (!current || !context.value || busy.value) return
  busy.value = true
  error.value = ''
  success.value = ''
  try {
    const result = await forumAction(current, context.value, input)
    if (current !== request) return
    if (input.action === 'quote' && result) {
      quote.value = result
      await nextTick()
      document.getElementById('forum-response')?.focus()
      return
    }
    if (input.action === 'create' && result) {
      await router.push({ query: { ...directory.value, thread: result } })
      return
    }
    if (input.action === 'edit' || input.action === 'report' || input.action === 'remove') {
      actionTick.value++
      if (input.action === 'report') success.value = 'Beitrag wurde gemeldet.'
    }
    retry.value++
  } catch (reason) {
    if (current !== request) return
    if (denied(reason)) {
      state.value = 'denied'
      data.value = undefined
      return
    }
    error.value = 'Aktion fehlgeschlagen. Eingaben und aktuellen Stand prüfen.'
  } finally {
    if (current === request) busy.value = false
  }
}
async function bulkModerate(payload: {
  ids: string[]
  field: 'pinned' | 'locked' | 'archived'
  value: boolean
}) {
  const current = request
  if (!current || !context.value?.moderator || busy.value || !payload.ids.length) return
  busy.value = true
  error.value = ''
  success.value = ''
  let failed = 0
  let deniedAny = false
  try {
    for (const threadId of payload.ids) {
      if (current !== request) return
      try {
        await current('moderate_forum_thread', {
          p_thread_id: threadId,
          p_locked: payload.field === 'locked' ? payload.value : null,
          p_pinned: payload.field === 'pinned' ? payload.value : null,
          p_archived: payload.field === 'archived' ? payload.value : null,
        })
      } catch (reason) {
        if (denied(reason)) {
          deniedAny = true
          break
        }
        failed++
      }
    }
    if (current !== request) return
    if (deniedAny) {
      state.value = 'denied'
      data.value = undefined
      return
    }
    retry.value++
    if (failed) error.value = `${failed} Thema/Themen konnten nicht aktualisiert werden.`
  } finally {
    if (current === request) busy.value = false
  }
}
async function resolveReportsBulk(ids: string[]) {
  const current = request
  const ctx = context.value
  if (!current || !ctx?.moderator || busy.value || !ids.length) return
  const targets = ctx.reports.filter((row) => ids.includes(row.id) && row.status !== 'resolved')
  if (!targets.length) return
  busy.value = true
  error.value = ''
  success.value = ''
  let failed = 0
  let deniedAny = false
  try {
    for (const report of targets) {
      if (current !== request) return
      try {
        await current('resolve_forum_report', { p_report_id: report.id, p_resolved: true })
      } catch (reason) {
        if (denied(reason)) {
          deniedAny = true
          break
        }
        failed++
      }
    }
    if (current !== request) return
    if (deniedAny) {
      state.value = 'denied'
      data.value = undefined
      return
    }
    retry.value++
    if (failed) error.value = `${failed} Meldung(en) konnten nicht als erledigt markiert werden.`
  } finally {
    if (current === request) busy.value = false
  }
}
async function requestDeleteThreads(rows: ForumThread[]) {
  const ctx = deleteCtx.value
  if (!ctx || !context.value?.moderator || !rows.length || busy.value) return
  error.value = ''
  success.value = ''
  if (deleteAllowed === undefined) {
    busy.value = true
    try {
      const access = await deletionAccess(ctx)
      if (ctx.signal.aborted) return
      const allowed = access.can_admin && access.kinds.includes('forum_thread')
      deleteAllowed = allowed
      canDeleteThreads.value = allowed
    } catch {
      if (!ctx.signal.aborted) {
        deleteAllowed = false
        canDeleteThreads.value = false
      }
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }
  if (!deleteAllowed) {
    error.value = 'Du hast keine Berechtigung für die endgültige Löschung von Forenthemen.'
    return
  }
  deleteTotal.value = rows.length
  deleteDone.value = 0
  deleteSkipped.value = 0
  advancingDelete = false
  deleteQueue.value = [...rows]
}
function requestDeleteThread() {
  if (selected.value) void requestDeleteThreads([selected.value])
}
function requestBulkDelete(rows: ForumThread[]) {
  void requestDeleteThreads(rows)
}
function formatDeleteSummary(finished: number, skipped: number) {
  return skipped
    ? `${finished} Thema/Themen endgültig gelöscht (${skipped} übersprungen).`
    : `${finished} Thema/Themen endgültig gelöscht.`
}
function finishDeleteQueue(wasSelected = false) {
  const finished = deleteDone.value
  const skipped = deleteSkipped.value
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  deleteSkipped.value = 0
  advancingDelete = false
  if (wasSelected) {
    void router.push({ query: directory.value })
  } else if (finished || skipped) {
    retry.value++
    success.value = formatDeleteSummary(finished, skipped)
  }
}
function onThreadDeleted() {
  const current = deleteQueue.value[0]
  if (!current) return
  advancingDelete = true
  deleteDone.value++
  const wasSelected = selected.value?.id === current.id
  const rest = deleteQueue.value.slice(1)
  deleteQueue.value = rest
  if (!rest.length) finishDeleteQueue(wasSelected)
}
function onThreadSkipped() {
  const current = deleteQueue.value[0]
  if (!current) return
  const rest = deleteQueue.value.slice(1)
  advancingDelete = false
  deleteSkipped.value++
  deleteQueue.value = rest
  if (!rest.length) finishDeleteQueue(false)
}
function onDeleteDialogOpen(open: boolean) {
  if (open) return
  if (advancingDelete) {
    advancingDelete = false
    return
  }
  finishDeleteQueue(false)
}
function reply() {
  key ||= safeRandomUuid()
  void act({ action: 'reply', message: message.value, quote: quote.value, key })
}
function topic() {
  void act({
    action: compose.value ? 'create' : 'metadata',
    title: title.value,
    category: category.value,
    message: message.value,
  })
}
</script>

<template>
  <section class="mx-auto max-w-4xl space-y-4 wrap-anywhere">
    <PageHeader
      :level="2"
      accent="blue"
      title="Forum"
      description="Fragen stellen, Antworten teilen und Themen diskutieren."
    >
      <template #actions>
        <UButton
          v-if="selected || compose || reports || !context"
          :to="{ query: directory }"
          color="neutral"
          variant="outline"
          class="rounded-full"
          >Alle Themen</UButton
        >
        <UButton
          v-if="context?.moderator && !reports"
          :to="{ query: { ...directory, reports: '1' } }"
          color="primary"
          variant="soft"
          class="rounded-full"
          >Meldungen</UButton
        >
        <UButton
          v-if="context && !selected && !compose && !reports && categories.length"
          :to="{ query: { ...directory, compose: '1' } }"
          color="primary"
          variant="solid"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          >Neues Thema</UButton
        >
      </template>
    </PageHeader>
    <AsyncState v-if="!context" :state="state" @retry="retry++" />
    <template v-else>
      <UAlert v-if="success" color="success" variant="subtle" role="status" :title="success" />
      <UAlert v-if="error" color="error" variant="subtle" role="alert" :title="error" />
      <ForumReportsView
        v-if="reports"
        :reports="context.reports"
        :directory="directory"
        :busy="busy"
        @action="act"
        @resolve-bulk="resolveReportsBulk"
      />
      <ForumThreadView
        v-else-if="compose || selected"
        v-model:title="title"
        v-model:category="category"
        v-model:message="message"
        v-model:quote="quote"
        :context="context"
        :categories="categories"
        :compose="compose"
        :busy="busy"
        :action-tick="actionTick"
        @action="act"
        @topic="topic"
        @reply="reply"
        @delete-thread="requestDeleteThread"
      />
      <template v-else>
        <ForumThreadList
          v-model:search="search"
          v-model:category="category"
          :categories="categories"
          :list="data?.list ?? []"
          :actor="context.actor"
          :unavailable="!!data?.unavailable"
          :moderator="context.moderator"
          :can-delete="canDeleteThreads"
          :archive="archive"
          :busy="busy"
          :directory="directory"
          @filter="filter"
          @bulk-moderate="bulkModerate"
          @bulk-delete="requestBulkDelete"
          @toggle-archive="router.push({ query: { ...directory, archived: archive ? undefined : '1' } })"
        />
        <ForumCategories
          v-if="context.moderator"
          :categories="context.categories"
          :busy="busy"
          @action="act"
        />
      </template>
      <PermanentDeletionDialog
        v-if="activeDeleteTarget && deleteCtx"
        :key="activeDeleteTarget.id"
        :open="true"
        :ctx="deleteCtx"
        kind="forum_thread"
        :target-id="activeDeleteTarget.id"
        :target-label="
          deleteTotal > 1
            ? `${deleteDone + deleteSkipped + 1} / ${deleteTotal}: ${activeDeleteTarget.title}`
            : activeDeleteTarget.title
        "
        :can-skip="deleteQueue.length > 1"
        @update:open="onDeleteDialogOpen"
        @deleted="onThreadDeleted"
        @skip="onThreadSkipped"
      />
    </template>
  </section>
</template>
