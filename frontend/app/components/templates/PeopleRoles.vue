<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import type { PeopleContext } from '~/lib/people-details'
import type { Person } from '~/lib/people-directory'
import {
  accountCompanies,
  accountLinks,
  accountRoles,
  changeLink,
  invitePerson,
  provisionCompany,
  roleChange,
  roleNames,
  type AccountCompany,
} from '~/lib/people-management'
const props = defineProps<{ ctx: PeopleContext; person?: Person; company?: string }>()
const emit = defineEmits<{ saved: []; busy: [value: boolean] }>()
const own = computed(() => props.ctx.session.user.id === props.person?.id)
const selected = ref<string[]>([...(props.person?.account?.roles ?? [])])
const fields = ref({
  name: '',
  email: '',
  role: props.company ? 'client' : '',
  organisation: props.company ?? '',
})
const available = shallowRef<string[]>()
const companies = shallowRef<AccountCompany[]>()
const newName = ref('')
const created = ref('')
const creating = computed(
  () =>
    !props.person &&
    fields.value.role === 'client' &&
    fields.value.organisation === 'new' &&
    props.ctx.permissions.includes('organisations.manage'),
)
const linked = ref<string[]>([])
const failed = ref(false)
const retry = ref(0)
const needsCompany = computed(() =>
  props.person
    ? selected.value.includes('client') && !props.person.account?.roles.includes('client')
    : fields.value.role === 'client',
)
const manageLinks = computed(
  () => props.person?.account?.active && props.person.account.roles.includes('client'),
)
const companyFailed = ref(false)
const review = ref(false)
const pending = ref(false)
const message = ref('')
const error = ref('')
const keys = new Map<string, string>()
const modified = computed(
  () =>
    JSON.stringify([...selected.value].sort()) !==
    JSON.stringify([...(props.person?.account?.roles ?? [])].sort()),
)
const disabled = computed(
  () =>
    pending.value ||
    !available.value ||
    !!message.value ||
    (props.person
      ? !modified.value || !selected.value.length
      : !fields.value.email || !available.value.includes(fields.value.role)) ||
    (needsCompany.value &&
      (creating.value
        ? !newName.value.trim() || !companies.value
        : !companies.value?.some((item) => item.id === fields.value.organisation))),
)
const status = {
  sent: 'Einladung versendet.',
  already_sent: 'Einladung bereits versendet.',
  in_progress: 'Die Einladung wird verarbeitet.',
  throttled: 'Zu viele Anfragen. Bitte versuche es später erneut.',
  idempotency_conflict: 'Anfragedaten geändert. Bitte öffne das Formular neu.',
  failed: 'Der Versand ist fehlgeschlagen.',
}
watch(
  retry,
  async () => {
    failed.value = false
    available.value = undefined
    try {
      const roles = await accountRoles(props.ctx, props.person)
      if (!props.ctx.signal.aborted) available.value = roles
    } catch {
      failed.value = true
    }
  },
  { immediate: true },
)
watch(
  [needsCompany, manageLinks, retry],
  async ([needed, manage], _, cleanup) => {
    if (!needed && !manage) return
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
    companyFailed.value = false
    companies.value = undefined
    try {
      const list = await accountCompanies(ctx)
      const links = manage && props.person ? await accountLinks(ctx, props.person) : []
      if (ctx.signal.aborted) return
      linked.value = links
      companies.value = list
    } catch {
      if (!ctx.signal.aborted) companyFailed.value = true
    }
  },
  { immediate: true },
)
function toggle(role: string) {
  selected.value = selected.value.includes(role)
    ? selected.value.filter((item) => item !== role)
    : [...selected.value, role]
}
const link = ref<{ id: string; remove: boolean }>()
function confirmLink(id: string, remove: boolean) {
  link.value = { id, remove }
  review.value = true
}
async function save() {
  if (pending.value || (!link.value && disabled.value)) return
  if (!review.value) {
    review.value = true
    return
  }
  pending.value = true
  emit('busy', true)
  error.value = ''
  try {
    if (props.person) {
      if (link.value) await changeLink(props.ctx, props.person, link.value.id, link.value.remove)
      else await roleChange(props.ctx, props.person, selected.value, fields.value.organisation)
      if (!props.ctx.signal.aborted) {
        if (own.value) window.location.reload()
        else emit('saved')
      }
    } else {
      const data = fields.value
      if (creating.value) {
        const name = newName.value.trim()
        const operation = 'company:' + name
        const token = keys.get(operation) ?? crypto.randomUUID()
        keys.set(operation, token)
        const id = await provisionCompany(props.ctx, name, token)
        if (props.ctx.signal.aborted) return
        companies.value = [...(companies.value ?? []).filter((item) => item.id !== id), { id, name }]
        data.organisation = id
        created.value = name
      }
      const key = JSON.stringify([
        data.email.trim().toLowerCase(),
        data.name.trim(),
        data.role,
        data.role === 'client' ? data.organisation : '',
      ])
      const id = keys.get(key) ?? crypto.randomUUID()
      keys.set(key, id)
      const result = await invitePerson(props.ctx, data, id)
      if (['sent', 'already_sent'].includes(result)) message.value = status[result]
      else error.value = status[result]
    }
  } catch {
    error.value = 'Änderung nicht bestätigt. Bitte prüfe die Eingaben und den aktuellen Kontostand.'
  } finally {
    pending.value = false
    emit('busy', false)
    review.value = false
    link.value = undefined
  }
}
function cancel() {
  review.value = false
  link.value = undefined
}
</script>
<template>
  <form class="grid min-w-0 gap-3 bg-muted/40 p-4 text-sm" @submit.prevent="save">
    <strong>{{ person ? 'Rollen bearbeiten' : 'Konto einladen' }}</strong>
    <p v-if="created" role="status">Unternehmen angelegt · {{ created }}</p>
    <AsyncState v-if="failed" state="unavailable" @retry="retry++" />
    <AsyncState v-else-if="!available" state="loading" />
    <AsyncState v-else-if="!available.length" state="denied" />
    <p v-else-if="message" role="status">{{ message }}</p>
    <template v-else>
      <template v-if="review">
        <p v-if="link" class="wrap-anywhere">
          {{ person?.display_name }} · {{ companies?.find((item) => item.id === link?.id)?.name }} ·
          {{ link.remove ? 'Zuordnung aufheben?' : 'Zuordnen?' }}
        </p>
        <template v-else>
          <p class="wrap-anywhere">
            {{ person?.display_name || fields.email }} ·
            {{ person ? selected.map((key) => roleNames[key]).join(', ') : roleNames[fields.role] }}
          </p>
          <p v-if="creating">
            Unternehmen „{{ newName.trim() }}“ anlegen und anschließend einladen? Das Unternehmen bleibt auch
            bei fehlgeschlagener Zustellung bestehen.
          </p>
          <p v-else-if="needsCompany">
            {{ companies?.find((item) => item.id === fields.organisation)?.name }}
          </p>
          <p v-if="own && !selected.includes('admin')" class="text-danger">
            Du gibst deine Administrationsrechte ab und verlierst den Zugriff auf geschützte Bereiche.
          </p>
        </template>
        <div class="flex flex-wrap gap-2">
          <Button type="submit" :disabled="pending">{{
            person ? 'Änderung bestätigen' : 'Einladung senden'
          }}</Button>
          <Button variant="outline" :disabled="pending" @click="cancel">Abbrechen</Button>
        </div>
      </template>
      <template v-else>
        <div v-if="person" class="flex flex-wrap gap-2">
          <Button
            v-for="role in available"
            :key="role"
            :variant="selected.includes(role) ? 'default' : 'outline'"
            :aria-pressed="selected.includes(role)"
            @click="toggle(role)"
            >{{ roleNames[role] }}</Button
          >
          <p v-for="role in selected.filter((key) => !available?.includes(key))" :key="role">
            {{ roleNames[role] }} (fest)
          </p>
        </div>
        <div v-else class="grid min-w-0 gap-3 md:grid-cols-3">
          <label>E-Mail-Adresse<Input v-model="fields.email" type="email" required maxlength="254" /></label>
          <label>Anzeigename<Input v-model="fields.name" maxlength="120" /></label>
          <label
            >Rolle<Select v-model="fields.role" required
              ><option value="">Bitte auswählen</option>
              <option v-for="role in available" :key="role" :value="role">
                {{ roleNames[role] }}
              </option></Select
            ></label
          >
        </div>
        <template v-if="needsCompany || manageLinks">
          <AsyncState v-if="companyFailed" state="unavailable" @retry="retry++" />
          <AsyncState v-else-if="!companies" state="loading" />
          <template v-else>
            <div
              v-for="item in companies.filter((item) => linked.includes(item.id))"
              :key="item.id"
              class="flex flex-wrap items-center gap-2"
            >
              <span>{{ item.name }}</span><Button
                variant="outline"
                size="sm"
                @click="confirmLink(item.id, true)"
                >Zuordnung aufheben</Button
              >
            </div>
            <label class="min-w-0"
              >Unternehmen<Select v-model="fields.organisation" class="min-w-0" :required="needsCompany"
                ><option value="">Bitte auswählen</option>
                <option v-if="!person && ctx.permissions.includes('organisations.manage')" value="new">
                  Neues Unternehmen anlegen
                </option>
                <option
                  v-for="item in companies.filter((item) => !linked.includes(item.id))"
                  :key="item.id"
                  :value="item.id"
                >
                  {{ item.name }}
                </option></Select
              ></label
            >
            <label v-if="creating"
              >Name des Unternehmens<Input v-model="newName" required maxlength="200"
            /></label>
            <Button
              v-if="manageLinks"
              class="justify-self-start"
              variant="outline"
              :disabled="!fields.organisation"
              @click="confirmLink(fields.organisation, false)"
              >Unternehmen zuordnen</Button
            >
          </template>
        </template>
        <Button type="submit" class="justify-self-start" :disabled="disabled">{{
          person ? 'Rollen prüfen' : 'Einladung prüfen'
        }}</Button>
      </template>
      <p v-if="error" class="text-danger" role="alert">{{ error }}</p>
    </template>
  </form>
</template>
