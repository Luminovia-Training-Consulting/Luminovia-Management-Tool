<script setup lang="ts">
import { useRoute } from '#app'
import { Bell } from 'lucide-vue-next'
import { ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AnnouncementCard from '~/components/organisms/AnnouncementCard.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import { useNoticeRevision, useNotices } from '~/composables/useNotices'
import {
  acknowledge,
  noticeRevision,
  notices,
  type Announcement,
  type AnnouncementCursor,
} from '~/lib/announcements'

const { request, failed, allowed, online, retry } = useNotices()
const route = useRoute()
const revision = useNoticeRevision()
const rows = shallowRef<Announcement[]>()
const cursors = shallowRef<AnnouncementCursor[]>([])
const next = shallowRef<AnnouncementCursor | null>(null)
const search = ref('')
const filter = ref('')
const error = ref('')
const busy = ref(false)
const state = ref<'denied' | 'loading' | 'unavailable'>('loading')
let run = 0

async function load() {
  const rpc = request.value
  const id = ++run
  error.value = ''
  busy.value = false
  rows.value = undefined
  next.value = null
  if (!rpc) {
    state.value = online.value ? 'denied' : 'unavailable'
    return
  }
  state.value = 'loading'
  const key = route.query.revision
  try {
    const [page, selected] = await Promise.all([
      notices(rpc, filter.value, cursors.value.at(-1)),
      typeof key === 'string' && key ? noticeRevision(rpc, key).catch(() => null) : undefined,
    ])
    if (run !== id) return
    if (selected === null) error.value = 'Diese Ausgabe ist nicht verfügbar.'
    rows.value = selected ? [selected, ...page.items.filter((item) => item.id !== selected.id)] : page.items
    next.value = page.has_more ? page.next_cursor : null
  } catch (reason) {
    if (run === id && !failed(reason)) state.value = 'unavailable'
  }
}

watch(
  [request, () => route.query.revision],
  () => {
    search.value = filter.value = ''
    cursors.value = []
    void load()
  },
  { immediate: true, flush: 'sync' },
)

function go(direction: number) {
  if (direction > 0 && next.value) cursors.value = [...cursors.value, next.value]
  else if (direction < 0) cursors.value = cursors.value.slice(0, -1)
  else {
    filter.value = search.value.trim()
    cursors.value = []
  }
  void load()
}

async function confirm(item: Announcement) {
  const rpc = request.value
  if (!rpc || busy.value) return
  const id = run
  busy.value = true
  try {
    const receipt = await acknowledge(rpc, item)
    if (request.value === rpc) {
      revision.value++
      if (run === id)
        rows.value = rows.value?.map((row) =>
          row.id === item.id ? { ...row, acknowledged_at: receipt } : row,
        )
    }
  } catch (reason) {
    if (run === id && !failed(reason)) error.value = 'Bestätigung fehlgeschlagen. Bitte erneut versuchen.'
  } finally {
    if (run === id) busy.value = false
  }
}
</script>

<template>
  <section class="mx-auto max-w-4xl space-y-4">
    <PageHeader
      :level="2"
      accent="peach"
      title="Ankündigungen"
      description="Aktuelle Hinweise und wichtige Mitteilungen."
    >
      <template #actions>
        <Button as-child variant="outline" shape="pill">
          <RouterLink to="/notifications"><Bell aria-hidden="true" />Benachrichtigungen</RouterLink>
        </Button>
        <Button v-if="allowed" as-child variant="tinted" shape="pill">
          <RouterLink to="/admin/announcements">Verwalten</RouterLink>
        </Button>
      </template>
    </PageHeader>
    <form class="flex flex-wrap gap-2" @submit.prevent="go(0)">
      <SearchField
        v-model="search"
        class="min-w-40 flex-1"
        label="Ankündigungen suchen"
        placeholder="Ankündigungen suchen"
        maxlength="160"
      />
      <Button type="submit" shape="pill" :disabled="busy">Suchen</Button>
    </form>
    <Alert v-if="error" tone="destructive">{{ error }}</Alert>
    <AsyncState v-if="!rows" :state="state" @retry="retry++" />
    <template v-else>
      <AsyncState v-if="!rows.length" state="empty" />
      <AnnouncementCard
        v-for="item in rows"
        :key="item.id"
        :item="item"
        :busy="busy"
        @acknowledge="confirm"
      />
      <nav v-if="next || cursors.length" class="flex justify-between gap-2" aria-label="Ankündigungen">
        <Button variant="outline" shape="pill" :disabled="!cursors.length || busy" @click="go(-1)"
          >Zurück</Button
        >
        <Button shape="pill" :disabled="!next || busy" @click="go(1)">Weiter</Button>
      </nav>
    </template>
  </section>
</template>
