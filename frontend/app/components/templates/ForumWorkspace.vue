<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { computed, nextTick, ref, shallowRef, watch } from 'vue'
import { RouterLink, type LocationQueryRaw } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ForumCategories from '~/components/organisms/ForumCategories.vue'
import ForumReportsView from '~/components/organisms/ForumReportsView.vue'
import ForumThreadList from '~/components/organisms/ForumThreadList.vue'
import ForumThreadView from '~/components/organisms/ForumThreadView.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { forumAction, readForum, type ForumAction, type ForumRequest } from '~/lib/forum'
import { sessionRequest } from '~/lib/order-request'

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
  [session, authenticated, () => JSON.stringify(permissions.value), () => JSON.stringify(route.query), retry],
  async (_v, _old, cleanup) => {
    const actor = session.value
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    request = undefined
    busy.value = false
    data.value = undefined
    state.value = 'loading'
    message.value = quote.value = title.value = error.value = ''
    search.value = text('q')
    category.value = text('category')
    if (!actor || !authenticated.value || !client) {
      state.value = 'denied'
      return
    }
    request = (name, args = {}) => sessionRequest(client, actor, name, args, ctrl.signal)
    try {
      const value = await readForum(request, actor.user.id, {
        search: search.value,
        category: category.value,
        archived: archive.value,
        thread: 'thread' in route.query ? text('thread') : undefined,
        reports: reports.value,
        compose: compose.value,
      })
      if (ctrl.signal.aborted) return
      data.value = value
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
      if (!ctrl.signal.aborted) state.value = denied(reason) ? 'denied' : 'unavailable'
    }
  },
  { immediate: true, flush: 'sync' },
)
async function act(input: ForumAction) {
  const current = request
  if (!current || !context.value || busy.value) return
  busy.value = true
  error.value = ''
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
function reply() {
  key ||= crypto.randomUUID()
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
        <Button v-if="selected || compose || reports || !context" as-child variant="outline" shape="pill"
          ><RouterLink :to="{ query: directory }">Alle Themen</RouterLink></Button
        >
        <Button v-if="context?.moderator && !reports" as-child variant="tinted" shape="pill"
          ><RouterLink :to="{ query: { ...directory, reports: '1' } }">Meldungen</RouterLink></Button
        >
        <Button
          v-if="context && !selected && !compose && !reports && categories.length"
          as-child
          variant="brand"
          shape="pill"
          ><RouterLink :to="{ query: { ...directory, compose: '1' } }">Neues Thema</RouterLink></Button
        >
      </template>
    </PageHeader>
    <AsyncState v-if="!context" :state="state" @retry="retry++" />
    <template v-else>
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <ForumReportsView
        v-if="reports"
        :reports="context.reports"
        :directory="directory"
        :busy="busy"
        @action="act"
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
        @action="act"
        @topic="topic"
        @reply="reply"
      />
      <template v-else>
        <ForumThreadList
          v-model:search="search"
          v-model:category="category"
          :categories="categories"
          :list="data?.list ?? []"
          :unavailable="!!data?.unavailable"
          :moderator="context.moderator"
          :archive="archive"
          :directory="directory"
          @filter="filter"
          @toggle-archive="router.push({ query: { ...directory, archived: archive ? undefined : '1' } })"
        />
        <ForumCategories
          v-if="context.moderator"
          :categories="context.categories"
          :busy="busy"
          @action="act"
        />
      </template>
    </template>
  </section>
</template>
