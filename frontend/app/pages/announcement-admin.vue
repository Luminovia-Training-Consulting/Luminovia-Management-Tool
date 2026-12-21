<script setup lang="ts">
import { RouterLink } from 'vue-router'
import { ref, watch, shallowRef } from 'vue'
import { useNotices, useNoticeRevision } from '~/composables/useNotices'
import {
  states,
  actions,
  adminNotices,
  noticeDetail,
  noticeCommand,
  sendNotice,
  type NoticeChange,
  type AnnouncementSummary,
  type AdminAnnouncement,
  type AnnouncementCursor,
} from '~/lib/announcements'
import { requestKey, type Attempt } from '~/lib/request-key'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AnnouncementEditor from '~/components/organisms/AnnouncementEditor.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Card from '~/components/ui/Card.vue'
definePageMeta({ path: '/admin/announcements' })
const { request, online, failed, allowed, retry } = useNotices(true)
const revision = useNoticeRevision()
const page = shallowRef<Awaited<ReturnType<typeof adminNotices>>>()
const source = shallowRef<AdminAnnouncement>()
const cursors = ref<AnnouncementCursor[]>([])
const filter = ref(''),
  state = ref(''),
  search = ref(''),
  selected = ref('')
const status = ref<'unavailable' | 'denied' | 'loading'>('loading')
const action = ref<NoticeChange['action']>()
const error = ref(''),
  success = ref(''),
  busy = ref(false)
let run = 0,
  attempt: Attempt | undefined
function reset() {
  action.value = undefined
  attempt = undefined
  source.value = undefined
  error.value = ''
}
async function load() {
  const rpc = request.value,
    id = ++run
  reset()
  page.value = undefined
  busy.value = false
  if (!rpc) {
    status.value = online.value ? 'denied' : 'unavailable'
    return
  }
  status.value = 'loading'
  try {
    const value = await adminNotices(rpc, allowed.value, filter.value, state.value, cursors.value.at(-1))
    if (run === id) page.value = value
  } catch (reason) {
    if (run === id && !failed(reason)) status.value = 'unavailable'
  }
}
watch(
  request,
  () => {
    success.value = search.value = selected.value = filter.value = state.value = ''
    cursors.value = []
    void load()
  },
  { immediate: true, flush: 'sync' },
)
function go(direction: number) {
  success.value = ''
  if (direction > 0 && page.value?.next_cursor) cursors.value.push(page.value.next_cursor)
  else if (direction < 0) cursors.value.pop()
  else {
    state.value = selected.value
    filter.value = search.value
    cursors.value = []
  }
  void load()
}
async function open(mode: NoticeChange['action'], row?: AnnouncementSummary) {
  const rpc = request.value,
    id = run
  if (!rpc || busy.value) return
  reset()
  success.value = ''
  busy.value = true
  try {
    if (row) {
      const item = await noticeDetail(rpc, allowed.value, row)
      if (run !== id) return
      source.value = item
    }
    action.value = mode
  } catch (reason) {
    if (run === id && !failed(reason))
      error.value = 'Stand konnte nicht bestätigt werden. Bitte Liste neu laden.'
  } finally {
    if (run === id) busy.value = false
  }
}
async function submit(change: NoticeChange) {
  const rpc = request.value,
    id = run
  if (!rpc || busy.value || action.value !== change.action) return
  busy.value = true
  error.value = ''
  try {
    const args = noticeCommand(allowed.value, change, source.value)
    attempt = requestKey(args, attempt)
    await sendNotice(rpc, args, attempt.key)
    if (run !== id) return
    revision.value++
    success.value = change.action === 'save' ? 'Entwurf gespeichert.' : 'Änderung bestätigt.'
    cursors.value = []
    await load()
  } catch (reason) {
    if (run === id && !failed(reason))
      error.value =
        reason instanceof Error && (reason.message === 'invalid-window' || reason.name === 'ZodError')
          ? 'Bitte Eingaben, Zeitzone und Zeitraum prüfen.'
          : 'Aktion fehlgeschlagen. Aktuellen Stand prüfen und erneut versuchen.'
  } finally {
    if (run === id) busy.value = false
  }
}
</script>
<template>
  <section class="mx-auto max-w-4xl space-y-4">
    <header class="flex flex-wrap items-center gap-2">
      <h1 class="me-auto text-2xl font-semibold">Ankündigungen verwalten</h1>
      <Button as-child variant="outline"><RouterLink to="/announcements">Lesen</RouterLink></Button>
      <Button v-if="page" :disabled="busy" @click="open('save')">Neuer Entwurf</Button>
    </header>
    <AsyncState v-if="!page" :state="status" @retry="retry++" />
    <template v-else>
      <form class="flex flex-wrap gap-2" @submit.prevent="go(0)">
        <SearchField
          v-model="search"
          label="Ankündigungen suchen"
          class="min-w-40 flex-1"
          placeholder="Ankündigungen suchen"
          maxlength="160"
        />
        <Select v-model="selected" class="md:w-48" aria-label="Status"
          ><option value="">Alle</option>
          <option v-for="(label, value) in states" :key="value" :value="value">{{ label }}</option></Select
        >
        <Button type="submit" variant="outline" :disabled="busy">Filtern</Button>
      </form>
      <p v-if="success" role="status">{{ success }}</p>
      <p v-if="error && !action" role="alert">{{ error }}</p>
      <AsyncState v-if="!page.items.length" state="empty" />
      <Card v-for="row in page.items" :key="row.id" class="space-y-3 [overflow-wrap:anywhere]">
        <div class="text-sm text-muted-foreground">
          {{ states[row.state] }} {{ row.state === 'published' && row.has_draft ? '· neuer Entwurf' : '' }} ·
          {{ new Date(row.updated_at).toLocaleString('de-DE') }}
        </div>
        <h2 class="text-lg font-semibold">{{ row.title_de }}</h2>
        <div class="flex flex-wrap gap-2">
          <template v-if="row.state !== 'archived'">
            <Button variant="outline" :disabled="busy" @click="open('save', row)">Bearbeiten</Button>
            <Button v-if="row.has_draft" :disabled="busy" @click="open('publish', row)"
              >Veröffentlichen</Button
            >
            <Button variant="ghost" :disabled="busy" @click="open('archive', row)"
              >Archivieren</Button
            ></template
          >
          <Button v-else variant="outline" :disabled="busy" @click="open('recover', row)"
            >Wiederherstellen</Button
          >
        </div>
      </Card>
      <nav
        v-if="page.has_more || cursors.length"
        class="flex justify-between gap-2"
        aria-label="Ankündigungen"
      >
        <Button :disabled="busy || !cursors.length" variant="outline" @click="go(-1)">Zurück</Button
        ><Button :disabled="busy || !page.next_cursor" @click="go(1)">Weiter</Button>
      </nav>
      <PanelDrawer
        v-if="action"
        open
        :title="action === 'save' ? (source ? 'Entwurf bearbeiten' : 'Neuer Entwurf') : actions[action]"
        @update:open="!busy && reset()"
      >
        <AnnouncementEditor :source="source" :busy="busy" :action="action" @submit="submit" />
        <p v-if="error" role="alert" class="mt-4 text-destructive">{{ error }}</p>
      </PanelDrawer>
    </template>
  </section>
</template>
