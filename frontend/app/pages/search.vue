<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue'
import { navigateTo, useRoute } from '#app'
import { RouterLink } from 'vue-router'
import PortalSearchForm from '~/components/molecules/PortalSearchForm.vue'
import PortalSearchResults from '~/components/organisms/PortalSearchResults.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { accessDenied } from '~/lib/scoped-rpc'
import { searchPortal, validSearch, mergeResults, type Criteria, type SearchPage } from '~/lib/portal-search'

const route = useRoute()
if (Object.keys(route.query).length || route.hash) await navigateTo('/search', { replace: true })
const term = ref('')
const category = ref('')
const applied = shallowRef<Criteria>()
const result = shallowRef<SearchPage>()
const error = ref<'unavailable' | 'denied'>()
const busy = ref(false)
const { request, online, refresh } = useScopedRpc()
watch(
  request,
  () => {
    busy.value = false
    result.value = applied.value = error.value = undefined
    term.value = category.value = ''
  },
  { flush: 'sync' },
)
async function run(next = false) {
  const rpc = request.value
  const criteria = next ? applied.value : { term: term.value.trim(), category: category.value }
  const old = next ? result.value : undefined
  if (!rpc || busy.value || !criteria || !validSearch(criteria) || (next && !old?.cursor)) return
  busy.value = true
  result.value = old
  applied.value = criteria
  error.value = undefined
  try {
    const page = await searchPortal(rpc, criteria, old?.cursor)
    if (request.value === rpc)
      result.value = old && !page.limited ? { ...page, items: mergeResults(old.items, page.items) } : page
  } catch (reason) {
    if (request.value !== rpc) return
    result.value = undefined
    error.value = accessDenied(reason) ? 'denied' : 'unavailable'
  } finally {
    if (request.value === rpc) busy.value = false
  }
}
</script>
<template>
  <div class="mx-auto grid max-w-4xl gap-5">
    <p class="text-sm text-muted-foreground">
      Durchsuche deine Kurse, Dateien, Nachrichten und weitere Bereiche.
    </p>
    <Card v-if="request">
      <PortalSearchForm v-model:term="term" v-model:category="category" :busy="busy" @submit="run()" />
    </Card>
    <AsyncState
      v-if="!request"
      :state="online ? 'denied' : 'unavailable'"
      :message="online ? undefined : 'Die Suche benötigt eine Internetverbindung.'"
      @retry="refresh"
    />
    <AsyncState v-else-if="error" :state="error" @retry="run()" />
    <AsyncState v-else-if="busy && !result" state="loading" />
    <Card v-else-if="result?.limited" role="status" class="grid justify-items-start gap-3">
      <p>
        Der Nachrichtenverlauf ist für die gemeinsame Suche zu groß. Wähle einen anderen Bereich oder öffne
        die Chats.
      </p>
      <Button as-child variant="outline"><RouterLink to="/chat">Chats öffnen</RouterLink></Button>
    </Card>
    <PortalSearchResults
      v-else-if="result?.items.length"
      :items="result.items"
      :more="!!result.cursor"
      :busy="busy"
      @more="run(true)"
    />
    <AsyncState v-else-if="result" state="empty" message="Keine Treffer. Versuche ein anderes Stichwort." />
  </div>
</template>
