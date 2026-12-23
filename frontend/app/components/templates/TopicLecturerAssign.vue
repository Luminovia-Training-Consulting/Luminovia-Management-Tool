<script setup lang="ts">
import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { accountLimit, readAccounts, type Person } from '~/lib/people-directory'
import { assignLecturerTopic, type TaxonomyTopic } from '~/lib/topics'
import type { AdminContext } from '~/lib/admin'

const props = defineProps<{ ctx: AdminContext; topic: TaxonomyTopic }>()
const open = defineModel<boolean>('open', { required: true })
const search = ref('')
const people = shallowRef<Person[]>([])
const chosen = ref('')
const busy = ref(false)
const message = ref('')
const failed = ref(false)
let controller: AbortController | undefined

onScopeDispose(() => controller?.abort())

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

async function find() {
  controller?.abort()
  controller = new AbortController()
  const { signal } = controller
  busy.value = true
  failed.value = false
  message.value = ''
  try {
    const matches: Person[] = []
    let offset = 0
    let total = Infinity
    while (offset < total && matches.length < 50 && offset < 250) {
      const page = await readAccounts(props.ctx.client, props.ctx.session, search.value, offset, signal)
      if (signal.aborted) return
      total = page.total
      for (const row of page.rows) {
        if (isEligibleCandidate(row)) matches.push(row)
      }
      if (page.rows.length < accountLimit) break
      offset += accountLimit
    }
    people.value = matches.slice(0, 50)
    chosen.value = ''
    if (!people.value.length) message.value = 'Keine passenden aktiven Dozierenden gefunden.'
  } catch {
    if (!signal.aborted) failed.value = true
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

watch(
  [open, () => props.topic.id],
  ([isOpen]) => {
    if (isOpen) void find()
    else controller?.abort()
  },
  { immediate: true },
)
async function assign() {
  if (!chosen.value || busy.value) return
  busy.value = true
  failed.value = false
  message.value = ''
  try {
    await assignLecturerTopic(props.ctx, chosen.value, props.topic.id)
    message.value = 'Dozent:in zugeordnet.'
  } catch {
    failed.value = true
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <Dialog v-model:open="open" title="Dozent:in zuordnen" :description="topic.label_de">
    <form class="grid gap-3 text-sm" @submit.prevent="find">
      <label class="grid gap-1 font-medium"
        >Person suchen<Input v-model="search" maxlength="100" :disabled="busy"
      /></label>
      <Button type="submit" variant="outline" shape="pill" class="justify-self-start" :disabled="busy"
        >Suchen</Button
      >
      <label v-if="people.length" class="grid gap-1 font-medium"
        >Person<Select v-model="chosen" :disabled="busy">
          <option value="">Bitte wählen</option>
          <option v-for="person in people" :key="person.id" :value="person.id">
            {{ person.display_name }}
          </option>
        </Select></label
      >
      <Alert v-if="failed" tone="destructive">Zuordnung nicht möglich. Bitte prüfe die Berechtigungen.</Alert>
      <Alert v-else-if="message" tone="info">{{ message }}</Alert>
    </form>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" shape="pill" :disabled="busy" @click="open = false">Abbrechen</Button>
        <Button shape="pill" :disabled="busy || !chosen" @click="assign">Zuordnen</Button>
      </div>
    </template>
  </Dialog>
</template>
