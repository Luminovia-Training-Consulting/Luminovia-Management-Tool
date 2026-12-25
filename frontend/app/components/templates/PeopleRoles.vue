<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleRolesFields from '~/components/organisms/PeopleRolesFields.vue'
import type { PeopleContext } from '~/lib/people-details'
import type { Person } from '~/lib/people-directory'
import {
  accountCompanies,
  accountLinks,
  accountRoles,
  changeLink,
  createAccountDirect,
  generateTemporaryPassword,
  invitePerson,
  isValidDirectPassword,
  provisionCompany,
  roleChange,
  roleNames,
  type AccountCompany,
} from '~/lib/people-management'
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{ ctx: PeopleContext; person?: Person; company?: string; inDialog?: boolean }>()
const emit = defineEmits<{
  saved: [message?: string, tone?: 'success' | 'warning']
  busy: [value: boolean]
  close: []
}>()
const own = computed(() => props.ctx.session.user.id === props.person?.id)
const selected = shallowRef<string[]>([...(props.person?.account?.roles ?? [])])
const mode = ref<'invite' | 'create'>('invite')
const password = ref('')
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
const linked = shallowRef<string[]>([])
const failed = ref(false)
const retry = ref(0)
const needsCompany = computed(() =>
  props.person
    ? selected.value.includes('client') && !props.person.account?.roles.includes('client')
    : fields.value.role === 'client',
)
const manageLinks = computed(() =>
  Boolean(props.person?.account?.active && props.person.account.roles.includes('client')),
)
const companyFailed = ref(false)
const review = ref(false)
const pending = ref(false)
const message = ref('')
const messageTone = ref<'success' | 'warning'>('success')
const error = ref('')
const keys = new Map<string, string>()

watch(mode, (next) => {
  if (next === 'create' && !password.value) password.value = generateTemporaryPassword()
})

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
      : !fields.value.email ||
        !available.value.includes(fields.value.role) ||
        (mode.value === 'create' && (!fields.value.name.trim() || !isValidDirectPassword(password.value)))) ||
    (needsCompany.value &&
      (creating.value
        ? !newName.value.trim() || !companies.value
        : !companies.value?.some((item) => item.id === fields.value.organisation))),
)
const status = {
  sent: 'Einladung versendet.',
  already_sent: 'Einladung bereits versendet.',
  in_progress: 'Die Anfrage wird verarbeitet.',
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
    const ctx = { ...props.ctx, signal: abortSignalAny([ctrl.signal, props.ctx.signal]) }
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
const link = shallowRef<{ id: string; remove: boolean }>()
function confirmLink(id: string, remove: boolean) {
  link.value = { id, remove }
  review.value = true
}
function regeneratePassword() {
  password.value = generateTemporaryPassword()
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
      if (link.value) {
        const removing = link.value.remove
        await changeLink(props.ctx, props.person, link.value.id, removing)
        if (!props.ctx.signal.aborted) {
          messageTone.value = 'success'
          message.value = removing
            ? 'Unternehmenszuordnung aufgehoben.'
            : 'Unternehmen erfolgreich zugeordnet.'
          emit('saved', message.value, 'success')
        }
      } else {
        await roleChange(props.ctx, props.person, selected.value, fields.value.organisation)
        if (!props.ctx.signal.aborted) {
          if (own.value) window.location.reload()
          else {
            messageTone.value = 'success'
            message.value = 'Rollen aktualisiert.'
            emit('saved', message.value, 'success')
          }
        }
      }
    } else {
      const data = fields.value
      if (creating.value) {
        const name = newName.value.trim()
        const operation = 'company:' + name
        const token = keys.get(operation) ?? safeRandomUuid()
        keys.set(operation, token)
        const id = await provisionCompany(props.ctx, name, token)
        if (props.ctx.signal.aborted) return
        companies.value = [...(companies.value ?? []).filter((item) => item.id !== id), { id, name }]
        data.organisation = id
        created.value = name
      }
      const key = JSON.stringify([
        mode.value,
        data.email.trim().toLowerCase(),
        data.name.trim(),
        data.role,
        data.role === 'client' ? data.organisation : '',
      ])
      const id = keys.get(key) ?? safeRandomUuid()
      keys.set(key, id)
      if (mode.value === 'create') {
        const result = await createAccountDirect(props.ctx, { ...data, password: password.value }, id)
        if (result.status === 'created') {
          if (result.access_email === 'failed') {
            messageTone.value = 'warning'
            message.value =
              'Konto erstellt, aber die Zugangs-E-Mail konnte nicht angefordert werden. Bitte über „Bestätigungsmail erneut senden“ nachholen.'
          } else {
            messageTone.value = 'success'
            message.value = 'Konto direkt erstellt und Zugangs-E-Mail angefordert.'
          }
          emit('saved', message.value, messageTone.value)
        } else {
          error.value = status[result.status]
        }
      } else {
        const result = await invitePerson(props.ctx, data, id)
        if (['sent', 'already_sent'].includes(result)) {
          messageTone.value = 'success'
          message.value = status[result]
          emit('saved', message.value, 'success')
        } else {
          error.value = status[result]
        }
      }
    }
  } catch {
    error.value = 'Änderung nicht bestätigt. Bitte prüfe die Eingaben und den aktuellen Kontostatus.'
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
function dismiss() {
  cancel()
  error.value = ''
  message.value = ''
  messageTone.value = 'success'
  mode.value = 'invite'
  password.value = ''
  selected.value = [...(props.person?.account?.roles ?? [])]
  fields.value = {
    name: '',
    email: '',
    role: props.company ? 'client' : '',
    organisation: props.company ?? '',
  }
  newName.value = ''
  emit('close')
}
</script>

<template>
  <form
    class="grid min-w-0 gap-3 text-sm"
    :class="inDialog ? '' : 'bg-surface-muted/35 p-4'"
    @submit.prevent="save"
  >
    <strong v-if="!inDialog" class="font-display">{{
      person ? 'Rollen bearbeiten' : 'Konto einladen'
    }}</strong>
    <UAlert
      v-if="created"
      color="success"
      variant="subtle"
      role="status"
      :description="'Unternehmen angelegt · ' + created"
    />
    <AsyncState v-if="failed" state="unavailable" @retry="retry++" />
    <AsyncState v-else-if="!available" state="loading" />
    <AsyncState v-else-if="!available.length" state="denied" />
    <template v-else-if="message">
      <UAlert :color="messageTone" variant="subtle" role="status" :description="message" />
      <div class="flex justify-end">
        <UButton type="button" color="neutral" variant="outline" class="rounded-full" @click="dismiss">
          Schließen
        </UButton>
      </div>
    </template>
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
          <p v-if="!person && mode === 'create'" class="text-xs text-muted">
            Das Konto wird direkt mit temporärem Startpasswort angelegt und eine Zugangs-E-Mail zum Setzen des
            eigenen Passworts automatisch versendet.
          </p>
          <p v-if="creating">
            Unternehmen „{{ newName.trim() }}“ anlegen und anschließend
            {{ mode === 'create' ? 'das Firmenkonto erstellen' : 'einladen' }}? Das Unternehmen bleibt auch
            bei fehlgeschlagener Zustellung bestehen.
          </p>
          <p v-else-if="needsCompany">
            {{ companies?.find((item) => item.id === fields.organisation)?.name }}
          </p>
          <UAlert
            v-if="own && !selected.includes('admin') && !selected.includes('owner')"
            color="warning"
            variant="subtle"
            role="status"
            description="Du gibst deine Administrationsrechte ab und verlierst den Zugriff auf geschützte Bereiche."
          />
        </template>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            v-if="inDialog"
            type="button"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="pending"
            @click="cancel"
          >
            Zurück
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="pending"
            @click="inDialog ? dismiss() : cancel()"
          >
            Abbrechen
          </UButton>
          <UButton type="submit" color="primary" variant="solid" class="rounded-full" :disabled="pending">
            {{
              person
                ? 'Änderung bestätigen'
                : mode === 'create'
                  ? 'Konto erstellen & Mail senden'
                  : 'Einladung senden'
            }}
          </UButton>
        </div>
      </template>
      <PeopleRolesFields
        v-else
        v-model:fields="fields"
        v-model:new-name="newName"
        v-model:mode="mode"
        v-model:password="password"
        :person="person"
        :available="available"
        :selected="selected"
        :needs-company="needsCompany"
        :manage-links="manageLinks"
        :creating="creating"
        :can-manage-orgs="ctx.permissions.includes('organisations.manage')"
        :company-failed="companyFailed"
        :companies="companies"
        :linked="linked"
        :disabled="disabled"
        :cancel-disabled="pending"
        @toggle="toggle"
        @retry="retry++"
        @confirm-link="confirmLink"
        @regenerate-password="regeneratePassword"
        @cancel="dismiss"
      />
      <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    </template>
  </form>
</template>
