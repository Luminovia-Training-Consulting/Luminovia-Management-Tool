<script setup lang="ts">
import { computed, ref, shallowRef, useId, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useDirtyGuard } from '~/composables/useDirtyGuard'
import { abortSignalAny } from '~/lib/abort-signal'
import { editFields, freshFields, saveCompanyFields, type CompanyDraft } from '~/lib/company-edits'
import type { CompanyContext, Company, CompanyContact } from '~/lib/company-directory'
import type { PeopleContext } from '~/lib/people-details'
import {
  canEditRoles,
  createAccountDirect,
  generateTemporaryPassword,
  invitePerson,
  isValidDirectPassword,
} from '~/lib/people-management'
import { readProfileRoles } from '~/lib/profile'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{ ctx: CompanyContext; company?: Company; person?: CompanyContact | null }>()
const emit = defineEmits<{ cancel: []; saved: [id: string, note?: string] }>()
const timeZoneListId = useId()
const fallbackTimeZones = [
  'Europe/Berlin',
  'Europe/Vienna',
  'Europe/Zurich',
  'Europe/London',
  'Europe/Paris',
  'Europe/Amsterdam',
  'UTC',
  'America/New_York',
  'America/Chicago',
  'America/Los_Angeles',
  'Asia/Tokyo',
  'Australia/Sydney',
] as const
const original = shallowRef<CompanyDraft>()
const draft = ref(editFields())
const failed = ref(false)
const busy = ref(false)
const error = ref('')
const retry = ref(0)
const callerRoles = shallowRef<readonly string[]>([])
const inviteAccount = ref(false)
const accountMode = ref<'invite' | 'create'>('invite')
const accountEmail = ref('')
const accountName = ref('')
const accountPassword = ref('')
const showAccountPassword = ref(false)
const copiedAccountPassword = ref(false)
const createdCompanyId = ref('')
const inviteError = ref('')
const keys = new Map<string, string>()
let context: CompanyContext | undefined

const timeZoneSuggestions = computed(() => {
  const supported = typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : []
  const current = draft.value.time_zone.trim()
  const browser = Intl.DateTimeFormat().resolvedOptions().timeZone
  return Array.from(
    new Set([current, browser, 'Europe/Berlin', 'UTC', ...supported, ...fallbackTimeZones].filter(Boolean)),
  )
})

const isCreatingCompany = computed(() => props.person === undefined && !props.company)
const peopleCtx = computed<PeopleContext | undefined>(() =>
  context
    ? {
        client: context.client,
        session: context.session,
        permissions: context.permissions,
        roles: callerRoles.value,
        signal: context.signal,
      }
    : undefined,
)
const canProvisionAccount = computed(() =>
  Boolean(isCreatingCompany.value && peopleCtx.value && canEditRoles(peopleCtx.value)),
)
const isDirty = computed(() => {
  if (busy.value || !original.value || createdCompanyId.value) return false
  const base = original.value
  const current = draft.value
  const fieldsDirty = (Object.keys(base) as Array<keyof CompanyDraft>).some(
    (key) => current[key] !== base[key],
  )
  if (fieldsDirty) return true
  if (isCreatingCompany.value && inviteAccount.value && canProvisionAccount.value) {
    return true
  }
  return false
})
useDirtyGuard(isDirty)

watch(accountMode, (mode) => {
  if (mode === 'create' && !accountPassword.value) accountPassword.value = generateTemporaryPassword()
})

watch(
  [() => props.ctx, () => props.company, () => props.person, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const ctx = { ...props.ctx, signal: abortSignalAny([ctrl.signal, props.ctx.signal]) }
    context = ctx
    original.value = undefined
    failed.value = false
    busy.value = false
    error.value = ''
    inviteError.value = ''
    createdCompanyId.value = ''
    try {
      const [snapshot, roles] = await Promise.all([
        props.person === null ? Promise.resolve(editFields()) : freshFields(ctx, props.company, props.person),
        isCreatingCompany.value && ctx.permissions.includes('users.manage')
          ? readProfileRoles(ctx.client, ctx.session, ctx.signal).catch(() => [])
          : Promise.resolve([]),
      ])
      if (ctx.signal.aborted) return
      original.value = snapshot
      draft.value = { ...snapshot }
      callerRoles.value = roles
    } catch {
      if (!ctx.signal.aborted) failed.value = true
    }
  },
  { immediate: true },
)

function regeneratePassword() {
  accountPassword.value = generateTemporaryPassword()
  copiedAccountPassword.value = false
}

async function copyAccountPassword() {
  if (!accountPassword.value) return
  try {
    await navigator.clipboard.writeText(accountPassword.value)
    copiedAccountPassword.value = true
    setTimeout(() => {
      copiedAccountPassword.value = false
    }, 2000)
  } catch {
    copiedAccountPassword.value = false
  }
}

const inviteInvalid = computed(() => {
  if (!inviteAccount.value || !canProvisionAccount.value) return false
  if (!accountEmail.value.trim()) return true
  if (accountMode.value === 'create') {
    return !accountName.value.trim() || !isValidDirectPassword(accountPassword.value)
  }
  return false
})

async function submit() {
  const ctx = context
  if (!ctx || ctx.signal.aborted || busy.value || !original.value || inviteInvalid.value) return
  busy.value = true
  error.value = ''
  inviteError.value = ''
  try {
    let companyId = createdCompanyId.value
    if (!companyId) {
      companyId = await saveCompanyFields(ctx, draft.value, original.value, props.company, props.person)
      if (ctx.signal.aborted) return
      if (isCreatingCompany.value && inviteAccount.value && canProvisionAccount.value) {
        createdCompanyId.value = companyId
      }
    }
    if (isCreatingCompany.value && inviteAccount.value && canProvisionAccount.value && peopleCtx.value) {
      const email = accountEmail.value.trim().toLowerCase()
      const name = accountName.value.trim()
      const mode = accountMode.value
      const opKey = JSON.stringify([mode, companyId, email, name])
      const idemKey = keys.get(opKey) ?? safeRandomUuid()
      keys.set(opKey, idemKey)
      if (mode === 'invite') {
        const result = await invitePerson(
          peopleCtx.value,
          { email, name, role: 'client', organisation: companyId },
          idemKey,
        )
        if (ctx.signal.aborted) return
        if (result === 'sent' || result === 'already_sent') {
          emit(
            'saved',
            companyId,
            result === 'sent'
              ? 'Unternehmen angelegt · Einladungsmail gesendet.'
              : 'Unternehmen angelegt · Einladungsmail bereits versendet.',
          )
          return
        }
        inviteError.value =
          result === 'throttled'
            ? 'Zu viele Anfragen. Bitte versuche es später erneut.'
            : 'Die Einladungsmail konnte nicht versendet werden. Das Unternehmen wurde bereits angelegt.'
        return
      } else {
        const result = await createAccountDirect(
          peopleCtx.value,
          { email, name, role: 'client', organisation: companyId, password: accountPassword.value },
          idemKey,
        )
        if (ctx.signal.aborted) return
        if (result.status === 'created') {
          emit(
            'saved',
            companyId,
            result.access_email === 'failed'
              ? 'Unternehmen & Firmenkonto angelegt, aber die Zugangsmail konnte nicht angefordert werden. Bitte unter Benutzerkonten erneut senden.'
              : 'Unternehmen angelegt · Firmenkonto erstellt & Zugangsmail versendet.',
          )
          return
        }
        inviteError.value =
          result.status === 'throttled'
            ? 'Zu viele Anfragen. Bitte versuche es später erneut.'
            : 'Das Firmenkonto konnte nicht direkt erstellt werden. Das Unternehmen wurde bereits angelegt.'
        return
      }
    }
    emit('saved', companyId)
  } catch (cause) {
    if (!ctx.signal.aborted) {
      if (createdCompanyId.value) {
        inviteError.value =
          'Das Unternehmen wurde bereits angelegt, aber die Konto-Einladung konnte nicht bestätigt werden. Bitte prüfe die Eingaben oder fahre ohne Mail fort.'
      } else {
        error.value =
          cause instanceof Error && cause.message === 'changed'
            ? 'Daten wurden geändert. Schließe das Formular und prüfe den aktuellen Stand.'
            : 'Speichern nicht bestätigt. Bitte prüfe die Eingaben und den aktuellen Stand.'
      }
    }
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
const companyStatusItems = [
  { label: 'Aktiv', value: 'active' },
  { label: 'Gesperrt / Archiviert', value: 'archived' },
]
const accountModeItems: Array<{ label: string; value: 'invite' | 'create' }> = [
  { label: 'Einladungslink per E-Mail', value: 'invite' },
  { label: 'Konto direkt erstellen & Zugangsmail senden', value: 'create' },
]
</script>
<template>
  <form class="grid min-w-0 gap-3 text-sm" @submit.prevent="submit">
    <h3 v-if="!isCreatingCompany" class="font-semibold">
      {{ person !== undefined ? 'Ansprechperson' : 'Unternehmen' }}
      {{ person || (person === undefined && company) ? 'bearbeiten' : 'anlegen' }}
    </h3>
    <AsyncState v-if="failed" state="unavailable" @retry="retry++" />
    <AsyncState v-else-if="!original" state="loading" />
    <fieldset v-else class="grid min-w-0 gap-3" :disabled="busy || !!createdCompanyId">
      <label class="grid gap-1 font-medium"
        >Name<UInput
          v-model="draft.name"
          :maxlength="person === undefined ? 200 : 120"
          required
          class="w-full"
      /></label>
      <template v-if="person !== undefined">
        <label class="grid gap-1 font-medium"
          >Position<UInput v-model="draft.position" maxlength="120" class="w-full"
        /></label>
        <label class="grid gap-1 font-medium"
          >E-Mail-Adresse<UInput v-model="draft.email" type="email" maxlength="254" class="w-full"
        /></label>
        <label class="grid gap-1 font-medium"
          >Telefon<UInput v-model="draft.phone" type="tel" maxlength="50" class="w-full"
        /></label>
      </template>
      <template v-else>
        <div class="grid gap-3 sm:grid-cols-2">
          <label class="grid gap-1 font-medium"
            >Ort<UInput v-model="draft.city" maxlength="120" class="w-full"
          /></label>
          <label class="grid gap-1 font-medium"
            >Land<UInput v-model="draft.country" maxlength="100" class="w-full"
          /></label>
        </div>
        <div class="grid gap-3 sm:grid-cols-2">
          <label class="grid gap-1 font-medium"
            >Branche<UInput v-model="draft.industry" maxlength="120" class="w-full"
          /></label>
          <label class="grid gap-1 font-medium">
            Zeitzone
            <UInput
              v-model="draft.time_zone"
              :list="timeZoneListId"
              placeholder="z. B. Europe/Berlin"
              required
              class="w-full"
            />
            <datalist :id="timeZoneListId">
              <option v-for="zone in timeZoneSuggestions" :key="zone" :value="zone" />
            </datalist>
          </label>
        </div>
        <label class="grid gap-1 font-medium"
          >Schlagwörter, mit Komma getrennt<UInput v-model="draft.tags" maxlength="1200" class="w-full"
        /></label>
      </template>
      <label class="grid gap-1 font-medium"
        >Interne Notizen<UTextarea
          v-model="draft.notes"
          :rows="3"
          :maxlength="person === undefined ? 8000 : 4000"
          class="w-full"
      /></label>
      <label class="grid gap-1 font-medium"
        >Status<USelect
          :model-value="draft.archived ? 'archived' : 'active'"
          :items="companyStatusItems"
          value-key="value"
          label-key="label"
          class="w-full"
          @update:model-value="draft.archived = String($event) === 'archived'"
      /></label>
    </fieldset>

    <section
      v-if="original && canProvisionAccount && !draft.archived"
      class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/35 p-4"
      aria-label="Direkt Firmenkonto anlegen und Mail senden"
    >
      <UCheckbox
        v-model="inviteAccount"
        :disabled="busy || !!createdCompanyId"
        label="Direkt Firmenkonto anlegen & Mail senden"
      />
      <fieldset v-if="inviteAccount" class="grid min-w-0 gap-3" :disabled="busy">
        <label class="grid gap-1 font-medium">
          Zugangsart
          <USelect
            v-model="accountMode"
            :items="accountModeItems"
            value-key="value"
            label-key="label"
            class="w-full"
          />
        </label>
        <div class="grid gap-3 sm:grid-cols-2">
          <label class="grid gap-1 font-medium">
            E-Mail-Adresse (Firmenkonto)
            <UInput v-model="accountEmail" type="email" maxlength="254" required class="w-full" />
          </label>
          <label class="grid gap-1 font-medium">
            Anzeigename{{ accountMode === 'create' ? '' : ' (optional)' }}
            <UInput
              v-model="accountName"
              maxlength="120"
              :required="accountMode === 'create'"
              class="w-full"
            />
          </label>
        </div>
        <div v-if="accountMode === 'create'" class="grid gap-1.5">
          <label class="grid gap-1 font-medium">
            Temporäres Startpasswort
            <div class="flex flex-wrap items-center gap-2">
              <UInput
                v-model="accountPassword"
                :type="showAccountPassword ? 'text' : 'password'"
                autocomplete="new-password"
                maxlength="128"
                required
                class="min-w-44 flex-1 font-mono"
              />
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                square
                :icon="showAccountPassword ? 'i-lucide-eye-off' : 'i-lucide-eye'"
                :aria-label="showAccountPassword ? 'Passwort verbergen' : 'Passwort anzeigen'"
                :aria-pressed="showAccountPassword"
                class="size-9 justify-center rounded-full"
                :disabled="busy"
                @click="showAccountPassword = !showAccountPassword"
              />
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                :icon="copiedAccountPassword ? 'i-lucide-check' : 'i-lucide-copy'"
                class="rounded-full"
                :disabled="busy || !accountPassword"
                @click="copyAccountPassword"
              >
                {{ copiedAccountPassword ? 'Kopiert' : 'Kopieren' }}
              </UButton>
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-refresh-cw"
                class="rounded-full whitespace-nowrap"
                :disabled="busy"
                @click="regeneratePassword"
              >
                Neu erzeugen
              </UButton>
            </div>
          </label>
          <p class="text-xs text-muted">
            Mind. 8 Zeichen mit Groß-/Kleinbuchstaben, Ziffer und Sonderzeichen. Der Link zur Passwortvergabe
            wird automatisch per E-Mail gesendet.
          </p>
        </div>
      </fieldset>
    </section>

    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <UAlert v-if="inviteError" color="warning" variant="subtle" role="status" :description="inviteError" />
    <div class="flex flex-wrap justify-end gap-2">
      <UButton
        v-if="createdCompanyId"
        type="button"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="emit('saved', createdCompanyId, 'Unternehmen angelegt (ohne bestätigte E-Mail).')"
      >
        Ohne Mail fortfahren
      </UButton>
      <UButton
        v-else
        type="button"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="emit('cancel')"
      >
        Abbrechen
      </UButton>
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="busy || !original || inviteInvalid"
      >
        {{
          createdCompanyId
            ? 'Mail erneut versuchen'
            : inviteAccount && canProvisionAccount && !draft.archived
              ? accountMode === 'create'
                ? 'Unternehmen & Konto erstellen'
                : 'Unternehmen anlegen & einladen'
              : 'Speichern'
        }}
      </UButton>
    </div>
  </form>
</template>
