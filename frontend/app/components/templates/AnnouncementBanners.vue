<script setup lang="ts">
import { useRoute } from '#app'
import { RouterLink } from 'vue-router'
import { ref, shallowRef, watch, computed } from 'vue'
import { useNotices, useNoticeRevision } from '~/composables/useNotices'
import { notices, acknowledge, type Announcement } from '~/lib/announcements'
import AnnouncementCard from '~/components/organisms/AnnouncementCard.vue'
const route = useRoute()
const { request, failed } = useNotices()
const revision = useNoticeRevision()
const items = shallowRef<Announcement[]>([])
const busy = ref(false)
const error = ref(false)
const paused = computed(() => route.path === '/announcements')
watch(
  [request, revision, paused],
  ([rpc, _rev, pause], _, cleanup) => {
    items.value = []
    error.value = false
    busy.value = false
    if (!rpc || pause) return
    let active = true
    let timer: ReturnType<typeof setTimeout>
    async function refresh() {
      if (!active || !rpc) return
      if (!busy.value && !document.hidden)
        try {
          const result = await notices(rpc, '', undefined, true)
          if (active && !busy.value) items.value = result.items
        } catch (reason) {
          if (active) {
            items.value = []
            failed(reason)
          }
        }
      if (active) timer = setTimeout(refresh, 30000)
    }
    timer = setTimeout(refresh, 300)
    cleanup(() => {
      active = false
      clearTimeout(timer)
    })
  },
  { immediate: true, flush: 'sync' },
)
async function confirm(item: Announcement) {
  const rpc = request.value
  if (!rpc || busy.value) return
  busy.value = true
  error.value = false
  try {
    await acknowledge(rpc, item)
    if (request.value === rpc) revision.value++
  } catch (reason) {
    if (request.value === rpc && !failed(reason)) error.value = true
  } finally {
    if (request.value === rpc) busy.value = false
  }
}
</script>
<template>
  <Transition name="portal-banner">
    <section v-if="items.length" aria-label="Ankündigungen" class="mb-5 grid gap-3">
      <TransitionGroup name="portal-banner">
        <AnnouncementCard
          v-for="item in items"
          :key="item.id"
          :item="item"
          :busy="busy"
          @acknowledge="confirm"
        />
      </TransitionGroup>
      <p v-if="error" role="alert">Bestätigung fehlgeschlagen. Bitte erneut versuchen.</p>
      <RouterLink to="/announcements" class="text-sm text-primary underline">Alle Ankündigungen</RouterLink>
    </section>
  </Transition>
</template>
