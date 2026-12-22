<script setup lang="ts">
import { ref, shallowRef, computed, onMounted, onUnmounted, watch } from 'vue'
import { type AdminContext, adminFailure } from '~/lib/admin'
import { kindNames, deletionStatus, deletionResources, type ResourcePage } from '~/lib/admin-deletions'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx } = defineProps<{ ctx: AdminContext }>()
const state = shallowRef<Awaited<ReturnType<typeof deletionStatus>>>()
const page = shallowRef<ResourcePage>()
const error = ref<'unavailable' | 'denied'>()
const busy = ref(false),
  limit = ref(25),
  kind = ref(''),
  query = ref('')
const labels = { pending: 'Ausstehend', failed: 'Fehlgeschlagen', completed: 'Abgeschlossen' }
const log = computed(() => state.value?.items.slice(0, limit.value) ?? [])
watch([kind, query], () => {
  page.value = undefined
})
async function refresh() {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  error.value = undefined
  try {
    if (!navigator.onLine) throw new Error('offline')
    state.value = await deletionStatus(ctx)
    if (kind.value && !state.value.kinds.includes(kind.value)) kind.value = ''
  } catch (cause) {
    fail(cause)
  } finally {
    busy.value = false
  }
}
function fail(cause: unknown) {
  state.value = undefined
  page.value = undefined
  error.value = adminFailure(cause)
}
async function search(cursor?: string) {
  if (!kind.value || busy.value) return
  busy.value = true
  try {
    page.value = await deletionResources(ctx, kind.value, query.value, cursor)
  } catch (cause) {
    fail(cause)
  } finally {
    busy.value = false
  }
}
let timer: ReturnType<typeof setInterval>
function poll() {
  if (document.visibilityState === 'visible') void refresh()
}
onMounted(() => {
  void refresh()
  timer = setInterval(poll, 30000)
  document.addEventListener('visibilitychange', poll)
})
onUnmounted(() => {
  clearInterval(timer)
  document.removeEventListener('visibilitychange', poll)
})
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <h1 class="font-display text-2xl font-semibold tracking-tight">Löschvorgänge</h1>
    <p>Diese Ansicht zeigt den Status. Neue Löschungen und Wiederholungen sind hier deaktiviert.</p>
    <AsyncState v-if="!state" :state="error ?? 'loading'" @retry="refresh" />
    <template v-else>
      <Card accent="pink" class="grid min-w-0 gap-3 rounded-2xl p-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="font-display text-lg font-semibold">Vorgänge ({{ state.items.length }})</h2>
          <Button variant="outline" shape="pill" :disabled="busy" @click="refresh">Aktualisieren</Button>
        </div>
        <p v-if="!log.length">Keine Vorgänge gemeldet.</p>
        <ul class="divide-y">
          <li
            v-for="row in log"
            :key="row.operation_id"
            class="grid min-w-0 gap-1 py-3 text-sm wrap-anywhere"
          >
            <strong>{{ kindNames[row.kind] ?? row.kind }} · {{ labels[row.status] }}</strong>
            <span>Vorgang {{ row.operation_id }}</span>
            <span>Datensatz {{ row.id }}</span>
          </li>
        </ul>
        <Button
          v-if="limit < state.items.length"
          variant="outline"
          shape="pill"
          class="justify-self-start"
          @click="limit += 25"
          >Weitere Vorgänge</Button
        >
      </Card>
      <Card v-if="state.kinds.length" accent="lilac" class="grid min-w-0 gap-3 rounded-2xl p-4">
        <h2 class="font-display text-lg font-semibold">Datensätze prüfen</h2>
        <form class="grid gap-3 md:grid-cols-[1fr_1fr_auto]" @submit.prevent="search()">
          <Select v-model="kind" aria-label="Datensatztyp" required :disabled="busy">
            <option value="">Datensatztyp auswählen</option>
            <option v-for="key in state.kinds" :key="key" :value="key">{{ kindNames[key] ?? key }}</option>
          </Select>
          <SearchField
            v-model="query"
            label="Datensätze durchsuchen"
            placeholder="Suchbegriff"
            maxlength="120"
            :disabled="busy"
          />
          <Button type="submit" variant="outline" :disabled="busy || !kind">Suchen</Button>
        </form>
        <template v-if="page">
          <p v-if="!page.items.length">Keine Treffer.</p>
          <ul class="divide-y">
            <li
              v-for="item in page.items"
              :key="item.id"
              class="grid min-w-0 gap-1 py-2 text-sm wrap-anywhere"
            >
              <strong>{{ item.label }}</strong><span>{{ item.owner_label }} {{ item.id }}</span>
            </li>
          </ul>
          <Button
            v-if="page.next_cursor"
            variant="outline"
            class="justify-self-start"
            :disabled="busy"
            @click="search(page.next_cursor)"
            >Nächste Seite</Button
          >
        </template>
      </Card>
    </template>
  </section>
</template>
