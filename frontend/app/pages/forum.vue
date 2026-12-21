<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { RouterLink } from 'vue-router'
import { computed, ref, shallowRef, watch, nextTick } from 'vue'
import { Pin, LockKeyhole, CheckCircle2 } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ForumPostItem from '~/components/organisms/ForumPostItem.vue'
import ForumCategories from '~/components/organisms/ForumCategories.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { sessionRequest } from '~/lib/order-request'
import { editable, forumAction, readForum, type ForumAction, type ForumRequest } from '~/lib/forum'
definePageMeta({ path: '/chats/forum' })
const route = useRoute(),
  router = useRouter()
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const data = shallowRef<Awaited<ReturnType<typeof readForum>>>()
const context = computed(() => data.value?.context)
const selected = computed(() => context.value?.selected)
const categories = computed(() => context.value?.categories.filter((c) => !c.archived) ?? [])
const retry = ref(0),
  state = ref<'loading' | 'unavailable' | 'denied'>('loading')
const search = ref(''),
  category = ref(''),
  title = ref(''),
  message = ref(''),
  quote = ref(''),
  busy = ref(false),
  error = ref('')
const text = (name: string) => (typeof route.query[name] === 'string' ? route.query[name] : '')
const compose = computed(() => 'compose' in route.query)
const reports = computed(() => route.query.reports === '1')
const archive = computed(() => route.query.archived === '1')
const directory = computed(() => ({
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
watch([message, quote], () => {
  key = ''
})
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
  <section class="mx-auto max-w-4xl space-y-4 [overflow-wrap:anywhere]">
    <header class="flex flex-wrap items-center gap-2">
      <h1 class="me-auto text-2xl font-semibold">Forum</h1>
      <Button v-if="selected || compose || reports || !context" as-child variant="outline"
        ><RouterLink :to="{ query: directory }">Alle Themen</RouterLink></Button
      >
      <Button v-if="context?.moderator && !reports" as-child variant="outline"
        ><RouterLink :to="{ query: { ...directory, reports: '1' } }">Meldungen</RouterLink></Button
      >
      <Button v-if="context && !selected && !compose && !reports && categories.length" as-child
        ><RouterLink :to="{ query: { ...directory, compose: '1' } }">Neues Thema</RouterLink></Button
      >
    </header>
    <AsyncState v-if="!context" :state="state" @retry="retry++" />
    <template v-else>
      <p v-if="error" role="alert" class="rounded-md border p-3 text-destructive">{{ error }}</p>
      <template v-if="reports">
        <h2 class="text-xl font-medium">Meldungen</h2>
        <AsyncState v-if="!context.reports.length" state="empty" />
        <Card v-for="r in context.reports" :key="r.id" class="space-y-2"
          ><p class="text-sm text-muted-foreground">
            {{ r.reporter_name || 'Mitglied' }} · {{ new Date(r.created_at).toLocaleString('de-DE') }}
          </p>
          <p>{{ r.reason }}</p>
          <div class="flex flex-wrap gap-2">
            <Button as-child variant="outline"
              ><RouterLink :to="{ query: { ...directory, thread: r.thread_id }, hash: '#post-' + r.post_id }"
                >Zum Beitrag</RouterLink
              ></Button
            ><Button :disabled="busy" @click="act({ action: 'resolve', id: r.id })">{{
              r.status === 'resolved' ? 'Wieder öffnen' : 'Als erledigt markieren'
            }}</Button>
          </div></Card
        >
      </template>
      <template v-else-if="compose || selected">
        <template v-if="selected">
          <div class="space-y-2">
            <p class="text-sm text-muted-foreground">
              {{ selected.category_label_de }} {{ selected.pinned ? '· Angeheftet' : '' }}
              {{ selected.locked ? '· Gesperrt' : '' }} {{ selected.archived ? '· Archiviert' : '' }}
            </p>
            <h2 class="text-xl font-semibold">{{ selected.title }}</h2>
            <div class="flex flex-wrap gap-2">
              <Button variant="outline" :disabled="busy" @click="act({ action: 'subscribe' })">{{
                selected.subscribed ? 'Abo beenden' : 'Abonnieren'
              }}</Button>
              <Button v-if="selected.accepted_post_id" variant="secondary" as-child
                ><a :href="'#post-' + selected.accepted_post_id">Zur Lösung</a></Button
              >
              <template v-if="context.moderator">
                <Button variant="ghost" :disabled="busy" @click="act({ action: 'pinned' })">{{
                  selected.pinned ? 'Lösen' : 'Anheften'
                }}</Button>
                <Button variant="ghost" :disabled="busy" @click="act({ action: 'locked' })">{{
                  selected.locked ? 'Entsperren' : 'Sperren'
                }}</Button>
                <Button variant="ghost" :disabled="busy" @click="act({ action: 'archived' })">{{
                  selected.archived ? 'Wiederherstellen' : 'Archivieren'
                }}</Button>
              </template>
            </div>
          </div>
        </template>
        <details
          v-if="
            compose ||
            (selected?.metadata_version &&
              (context.moderator || (selected.owner_id === context.actor && editable(selected))))
          "
          :open="compose"
          class="rounded-lg border p-4"
        >
          <summary class="cursor-pointer font-medium">
            {{ compose ? 'Neues Thema' : 'Thema bearbeiten' }}
          </summary>
          <form class="mt-4 grid gap-3" @submit.prevent="topic">
            <label>Titel<Input v-model="title" required maxlength="200" /></label>
            <label
              >Kategorie<Select v-model="category" required
                ><option v-for="c in categories" :key="c.id" :value="c.id">{{ c.label_de }}</option></Select
              ></label
            >
            <label v-if="compose"
              >Beitrag<Textarea
                v-model="message"
                required
                maxlength="40000"
                placeholder="## Überschrift oder > Zitat"
            /></label>
            <Button type="submit" :disabled="busy || !categories.length">{{
              compose ? 'Thema erstellen' : 'Thema speichern'
            }}</Button>
          </form>
        </details>
        <ForumPostItem
          v-for="post in context.posts"
          :key="post.id"
          :context="context"
          :post="post"
          :busy="busy"
          @action="act"
        />
        <form
          v-if="selected && editable(selected) && context.posts.length < 500"
          class="grid gap-3"
          @submit.prevent="reply"
        >
          <div v-if="quote">
            <blockquote
              class="max-h-36 overflow-auto whitespace-pre-wrap border-s-2 ps-3 text-muted-foreground"
            >
              {{ quote }}
            </blockquote>
            <Button variant="ghost" @click="quote = ''">Zitat entfernen</Button>
          </div>
          <label
            >Antwort<Textarea
              id="forum-response"
              v-model="message"
              required
              maxlength="40000"
              placeholder="## Überschrift oder > Zitat"
          /></label>
          <Button type="submit" :disabled="busy || !message.trim()">Antwort senden</Button>
        </form>
        <p v-else-if="selected" class="text-muted-foreground">Keine weiteren Antworten möglich.</p>
      </template>
      <template v-else>
        <form class="flex flex-wrap gap-2" @submit.prevent="filter">
          <SearchField
            v-model="search"
            class="min-w-40 flex-1"
            label="Themen suchen"
            placeholder="Themen suchen"
            maxlength="200"
          />
          <Select v-model="category" class="md:w-48" aria-label="Kategorie"
            ><option value="">Alle Kategorien</option>
            <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.label_de }}</option></Select
          >
          <Button type="submit" variant="outline">Filtern</Button>
          <Button
            v-if="context.moderator"
            variant="secondary"
            :aria-pressed="archive"
            @click="router.push({ query: { ...directory, archived: archive ? undefined : '1' } })"
            >{{ archive ? 'Archiv ausblenden' : 'Archiv einblenden' }}</Button
          >
        </form>
        <AsyncState
          v-if="!data?.list.length"
          state="empty"
          :message="data?.unavailable ? 'Kategorie nicht verfügbar.' : 'Keine Themen gefunden.'"
        />
        <RouterLink
          v-for="item in data?.list"
          :key="item.id"
          class="block space-y-2 rounded-xl border bg-card p-4 hover:border-primary"
          :to="{ query: { ...directory, thread: item.id } }"
        >
          <div class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
            {{ item.category_label_de }} {{ item.archived ? '· Archiviert' : ''
            }}<Pin v-if="item.pinned" class="size-4" aria-label="Angeheftet" /><LockKeyhole
              v-if="item.locked"
              class="size-4"
              aria-label="Gesperrt"
            /><CheckCircle2 v-if="item.accepted_post_id" class="size-4" aria-label="Gelöst" />
          </div>
          <h2 class="font-semibold">{{ item.title }}</h2>
          <p class="text-sm text-muted-foreground">
            {{ item.owner_name || 'Mitglied' }} · {{ item.post_count }} Beiträge · Letzte Aktivität
            {{ new Date(item.updated_at).toLocaleString('de-DE') }}
          </p>
        </RouterLink>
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
