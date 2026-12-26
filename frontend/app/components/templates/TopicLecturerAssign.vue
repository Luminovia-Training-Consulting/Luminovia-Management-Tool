<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { accountLimit, readAccounts, type Person } from '~/lib/people-directory'
import { assignLecturerTopic, type TaxonomyTopic } from '~/lib/topics'
import type { AdminContext } from '~/lib/admin'
import { abortSignalAny } from '~/lib/abort-signal'

const props = defineProps<{
  ctx: AdminContext
  topic?: TaxonomyTopic
  topics?: readonly TaxonomyTopic[]
}>()
const open = defineModel<boolean>('open', { required: true })
const search = ref('')
const people = shallowRef<Person[]>([])
const selectedIds = shallowRef<string[]>([])
const busy = ref(false)
const loadingMore = ref(false)
const message = ref('')
const failed = ref(false)
const failedMessage = ref('')
const offset = ref(0)
const total = ref(0)
const hasMore = ref(false)
let controller: AbortController | undefined
let searchTimer: ReturnType<typeof setTimeout> | undefined

onScopeDispose(() => {
  controller?.abort()
  if (searchTimer) clearTimeout(searchTimer)
})

const targetTopics = computed<readonly TaxonomyTopic[]>(() => {
  if (props.topics?.length) return props.topics
  return props.topic ? [props.topic] : []
})
const dialogDescription = computed(() => {
  if (targetTopics.value.length === 1) return targetTopics.value[0]?.label_de ?? ''
  return `${targetTopics.value.length} ausgewählte Themen`
})
const targetKey = computed(() => targetTopics.value.map((item) => item.id).join(','))

const selectedSet = computed(() => new Set(selectedIds.value))

function isEligibleCandidate(person: Person) {
  const account = person.account
  if (!account || !account.active || person.id === props.ctx.session.user.id) return false
  if (!account.roles.some((role) => role === 'lecturer' || role === 'senior_lecturer')) return false
  const actorIsAdminOrOwner = props.ctx.roles.some((role) => role === 'admin' || role === 'owner')
  if (
    !actorIsAdminOrOwner &&
    account.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')
  ) {
    return false
  }
  return true
}

function togglePerson(id: string, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
}

function selectAllLoaded() {
  selectedIds.value = people.value.map((person) => person.id)
}

function clearSelection() {
  selectedIds.value = []
}

async function fetchBatch(append: boolean) {
  controller?.abort()
  const ctrl = new AbortController()
  controller = ctrl
  const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
  if (append) {
    loadingMore.value = true
  } else {
    busy.value = true
    people.value = []
    selectedIds.value = []
    offset.value = 0
    total.value = 0
    hasMore.value = false
  }
  failed.value = false
  failedMessage.value = ''
  message.value = ''
  try {
    const existingIds = new Set(append ? people.value.map((person) => person.id) : [])
    const collected: Person[] = []
    let cursor = append ? offset.value : 0
    let knownTotal = append ? total.value : Infinity
    const targetCount = 25
    while (cursor < knownTotal && collected.length < targetCount) {
      const page = await readAccounts(props.ctx.client, props.ctx.session, search.value, cursor, signal)
      if (signal.aborted) return
      knownTotal = page.total
      for (const row of page.rows) {
        if (isEligibleCandidate(row) && !existingIds.has(row.id)) {
          existingIds.add(row.id)
          collected.push(row)
        }
      }
      cursor += page.rows.length
      if (page.rows.length < accountLimit || cursor >= knownTotal) {
        break
      }
    }
    offset.value = cursor
    total.value = Number.isFinite(knownTotal) ? knownTotal : cursor
    hasMore.value = cursor < total.value
    people.value = append ? [...people.value, ...collected] : collected
    if (!people.value.length) message.value = 'Keine passenden aktiven Dozierenden gefunden.'
  } catch {
    if (!signal.aborted) {
      failed.value = true
      failedMessage.value = 'Suche fehlgeschlagen. Bitte prüfe die Berechtigungen.'
    }
  } finally {
    if (!signal.aborted) {
      busy.value = false
      loadingMore.value = false
    }
  }
}

watch(search, () => {
  if (!open.value) return
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => {
    void fetchBatch(false)
  }, 250)
})

watch(
  [open, targetKey],
  ([isOpen]) => {
    if (isOpen) void fetchBatch(false)
    else {
      controller?.abort()
      if (searchTimer) {
        clearTimeout(searchTimer)
        searchTimer = undefined
      }
    }
  },
  { immediate: true },
)

async function assign() {
  if (!selectedIds.value.length || !targetTopics.value.length || busy.value) return
  busy.value = true
  failed.value = false
  failedMessage.value = ''
  message.value = ''
  let ok = 0
  let failedCount = 0
  try {
    for (const userId of [...selectedIds.value]) {
      for (const topic of targetTopics.value) {
        if (props.ctx.signal.aborted) return
        try {
          await assignLecturerTopic(props.ctx, userId, topic.id)
          ok++
        } catch {
          failedCount++
        }
      }
    }
    if (props.ctx.signal.aborted) return
    if (ok && !failedCount) {
      message.value =
        targetTopics.value.length === 1
          ? ok === 1
            ? 'Dozent:in zugeordnet.'
            : `${ok} Dozierende zugeordnet.`
          : `${ok} Zuordnung(en) über ${targetTopics.value.length} Themen gespeichert.`
      selectedIds.value = []
    } else if (ok && failedCount) {
      failed.value = true
      failedMessage.value = `${ok} zugeordnet, ${failedCount} fehlgeschlagen. Bitte prüfe die Berechtigungen.`
    } else {
      failed.value = true
      failedMessage.value = 'Zuordnung nicht möglich. Bitte prüfe die Berechtigungen.'
    }
  } finally {
    if (!props.ctx.signal.aborted) busy.value = false
  }
}
</script>

<template>
  <UModal
    :open="open"
    :dismissible="!busy"
    :close="!busy"
    title="Dozent:in zuordnen"
    :description="dialogDescription"
    @update:open="
      (v) => {
        if (!busy) open = v
      }
    "
  >
    <template #body>
      <form class="grid gap-3 text-sm" @submit.prevent="fetchBatch(false)">
        <div class="flex flex-wrap items-end gap-2">
          <label class="grid min-w-0 flex-1 gap-1 font-medium">
            Person suchen
            <SearchField
              v-model="search"
              label="Person suchen"
              maxlength="100"
              :disabled="busy"
              placeholder="Name oder ID"
              @keydown.enter.prevent="fetchBatch(false)"
            />
          </label>
          <UButton
            type="submit"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || loadingMore"
            >Suchen</UButton
          >
        </div>
        <div v-if="people.length" class="grid gap-2">
          <div
            class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 py-2 text-xs"
          >
            <div class="flex flex-wrap items-center gap-2">
              <UBadge color="neutral" variant="outline" class="tabular-nums"
                >{{ selectedIds.length }} ausgewählt</UBadge
              >
              <span class="text-muted tabular-nums">
                {{ people.length }} geladen ({{ offset }} / {{ total }} Konten geprüft)
              </span>
            </div>
            <div class="flex flex-wrap gap-1.5">
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                :disabled="busy || selectedIds.length === people.length"
                @click="selectAllLoaded"
              >
                Alle auswählen
              </UButton>
              <UButton
                v-if="selectedIds.length"
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                class="rounded-full"
                :disabled="busy"
                @click="clearSelection"
              >
                Auswahl aufheben
              </UButton>
            </div>
          </div>
          <ul
            class="max-h-64 divide-y divide-hairline/80 overflow-y-auto rounded-xl border border-hairline px-3"
          >
            <li v-for="person in people" :key="person.id" class="py-2">
              <UCheckbox
                :model-value="selectedSet.has(person.id)"
                :disabled="busy"
                @update:model-value="togglePerson(person.id, $event === true)"
              >
                <template #label>
                  <span class="font-medium wrap-anywhere">{{ person.display_name }}</span>
                </template>
              </UCheckbox>
            </li>
          </ul>
          <UButton
            v-if="hasMore"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="justify-self-start rounded-full"
            :disabled="busy || loadingMore"
            @click="fetchBatch(true)"
          >
            {{ loadingMore ? 'Lädt weitere…' : 'Weitere laden' }}
          </UButton>
        </div>
        <UAlert v-if="failed" color="error" variant="subtle" role="alert" :title="failedMessage" />
        <UAlert v-else-if="message" color="success" variant="subtle" role="status" :title="message" />
      </form>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="open = false"
          >Schließen</UButton
        >
        <UButton
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy || loadingMore || !selectedIds.length"
          @click="assign"
        >
          {{ selectedIds.length > 1 ? `${selectedIds.length} zuordnen` : 'Zuordnen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
