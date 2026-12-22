<script setup lang="ts">
import { RouterLink } from 'vue-router'
import { ref, watch, shallowRef } from 'vue'
import { useNotices, useNoticeRevision } from '~/composables/useNotices'
import {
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
import PageHeader from '~/components/atoms/PageHeader.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AnnouncementAdminFilterBar from '~/components/molecules/AnnouncementAdminFilterBar.vue'
import AnnouncementAdminCard from '~/components/molecules/AnnouncementAdminCard.vue'
import AnnouncementEditor from '~/components/organisms/AnnouncementEditor.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'

const { request, online, failed, allowed, retry } = useNotices(true)
const revision = useNoticeRevision()
const page = shallowRef<Awaited<ReturnType<typeof adminNotices>>>()
const source = shallowRef<AdminAnnouncement>()
const cursors = shallowRef<AnnouncementCursor[]>([])
const filter = ref('')
const state = ref('')
const search = ref('')
const selected = ref('')
const status = ref<'unavailable' | 'denied' | 'loading'>('loading')
const action = ref<NoticeChange['action']>()
const error = ref('')
const success = ref('')
const busy = ref(false)
let run = 0
let attempt: Attempt | undefined

function reset() {
  action.value = undefined
  attempt = undefined
  source.value = undefined
  error.value = ''
}

async function load() {
  const rpc = request.value
  const id = ++run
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
  if (direction > 0 && page.value?.next_cursor) cursors.value = [...cursors.value, page.value.next_cursor]
  else if (direction < 0) cursors.value = cursors.value.slice(0, -1)
  else {
    state.value = selected.value
    filter.value = search.value
    cursors.value = []
  }
  void load()
}

async function open(mode: NoticeChange['action'], row?: AnnouncementSummary) {
  const rpc = request.value
  const id = run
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
  const rpc = request.value
  const id = run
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
    <PageHeader :level="2" accent="peach" title="Ankündigungen verwalten">
      <template #actions>
        <Button as-child variant="outline" shape="pill"
          ><RouterLink to="/announcements">Lesen</RouterLink></Button
        >
        <Button v-if="page" variant="brand" shape="pill" :disabled="busy" @click="open('save')"
          >Neuer Entwurf</Button
        >
      </template>
    </PageHeader>
    <AsyncState v-if="!page" :state="status" @retry="retry++" />
    <template v-else>
      <AnnouncementAdminFilterBar
        v-model:search="search"
        v-model:selected="selected"
        :busy="busy"
        @filter="go(0)"
      />
      <Alert v-if="success" tone="success">{{ success }}</Alert>
      <Alert v-if="error && !action" tone="destructive">{{ error }}</Alert>
      <AsyncState v-if="!page.items.length" state="empty" />
      <AnnouncementAdminCard v-for="row in page.items" :key="row.id" :row="row" :busy="busy" @open="open" />
      <nav
        v-if="page.has_more || cursors.length"
        class="flex justify-between gap-2"
        aria-label="Ankündigungen"
      >
        <Button :disabled="busy || !cursors.length" variant="outline" shape="pill" @click="go(-1)"
          >Zurück</Button
        ><Button :disabled="busy || !page.next_cursor" shape="pill" @click="go(1)">Weiter</Button>
      </nav>
      <PanelDrawer
        v-if="action"
        open
        :title="action === 'save' ? (source ? 'Entwurf bearbeiten' : 'Neuer Entwurf') : actions[action]"
        @update:open="!busy && reset()"
      >
        <AnnouncementEditor :source="source" :busy="busy" :action="action" @submit="submit" />
        <Alert v-if="error" tone="destructive" class="mt-4">{{ error }}</Alert>
      </PanelDrawer>
    </template>
  </section>
</template>
