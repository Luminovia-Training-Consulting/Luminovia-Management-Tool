<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, onScopeDispose, ref, shallowRef } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import type { CompanyContext, Company } from '~/lib/company-directory'
import {
  dispatch,
  initialContact,
  updateDispatch,
  maxMeetingUrlLength,
  type Dispatch,
  type DispatchAction,
  type ClassDraft,
} from '~/lib/company-dispatch'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import SearchField from '~/components/atoms/SearchField.vue'
import { abortSignalAny } from '~/lib/abort-signal'
const props = withDefaults(
  defineProps<{ ctx: CompanyContext; company: Company; autoLoad?: boolean; embedded?: boolean }>(),
  { autoLoad: false, embedded: false },
)
const emit = defineEmits<{
  changed: []
  'default-contact': [
    payload: {
      contactId: string | null
      source: 'company_default' | 'company_single' | 'none' | null
      ready: boolean
    },
  ]
}>()
const { capabilities } = useInstallation()
const lms = computed(() => !!capabilities.value?.lms && !capabilities.value.academy)
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())
const ctx = { ...props.ctx, signal: abortSignalAny([ctrl.signal, props.ctx.signal]) }
const current = shallowRef<Dispatch>(),
  editing = ref<ClassDraft>(),
  adding = ref(false)
const contact = ref(''),
  classSearch = ref(''),
  newContact = ref({ name: '', phone: '', email: '' }),
  busy = ref(false),
  notice = ref(''),
  noticeTone = ref<'success' | 'destructive'>('success'),
  copiedClassId = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

const filteredClasses = computed(() => {
  const rows = current.value?.classes ?? []
  const term = classSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return rows
  return rows.filter((row) =>
    [row.name, row.meeting_url ?? ''].some((val) => val.toLocaleLowerCase('de').includes(term)),
  )
})

async function copyMeetingUrl(classId: string, url: string) {
  if (!url) return
  try {
    await navigator.clipboard.writeText(url)
    copiedClassId.value = classId
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      if (copiedClassId.value === classId) copiedClassId.value = ''
    }, 2000)
  } catch {
    copiedClassId.value = ''
  }
}

const automatic = computed(() =>
  current.value?.contact_source === 'company_single'
    ? current.value.contacts.find((row) => row.id === current.value?.contact_id)
    : undefined,
)
const contactItems = computed(() => {
  const value = current.value
  if (!value) return []
  return [
    selectItem(automatic.value ? 'Automatisch · ' + automatic.value.name : 'Kein Standardkontakt', ''),
    ...value.contacts.map((row) => selectItem(`${row.name}${row.email ? ' · ' + row.email : ''}`, row.id)),
    ...(automatic.value ? [selectItem('Keinen Standardkontakt verwenden', 'none')] : []),
  ]
})
async function load(action?: DispatchAction) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  notice.value = ''
  try {
    const value =
      action && current.value
        ? await updateDispatch(ctx, props.company, current.value, action, lms.value)
        : await dispatch(ctx, props.company)
    if (ctx.signal.aborted) return
    current.value = value
    contact.value = initialContact(value)
    editing.value = undefined
    adding.value = false
    newContact.value = { name: '', phone: '', email: '' }
    emit('default-contact', {
      contactId: value.contact_id,
      source: value.contact_source ?? null,
      ready: true,
    })
    if (action) {
      notice.value = 'Einstellung gespeichert.'
      noticeTone.value = 'success'
    }
    if (action?.kind === 'create') emit('changed')
  } catch (error) {
    if (ctx.signal.aborted) return
    noticeTone.value = 'destructive'
    if (error instanceof Error && error.message === 'meeting') {
      notice.value = 'Bitte einen gültigen HTTPS-Link zur Teilnahme eingeben.'
    } else if (!action) {
      current.value = undefined
      emit('default-contact', { contactId: null, source: null, ready: false })
      notice.value = 'Keine Bestätigung. Bitte den aktuellen Stand erneut abrufen.'
    } else {
      notice.value = 'Speichern nicht bestätigt. Der zuletzt geladene Stand bleibt erhalten.'
    }
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function setDefaultContact(id: string) {
  if (busy.value || ctx.signal.aborted) return
  let review = current.value
  if (!review || !review.contacts.some((row) => row.id === id)) {
    await load()
    review = current.value
    if (!review || ctx.signal.aborted) return
  }
  if (!review.contacts.some((row) => row.id === id)) {
    noticeTone.value = 'destructive'
    notice.value = 'Kontakt ist für den Standardkontakt nicht verfügbar.'
    return
  }
  await load({ kind: 'select', id })
}
function refresh() {
  return load()
}
defineExpose({ setDefaultContact, refresh })
onMounted(() => {
  if (props.autoLoad) void load()
})
</script>
<template>
  <section class="grid min-w-0 gap-4 text-sm" :class="embedded ? '' : 'border-t border-hairline pt-3'">
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="load()"
        >{{
          current ? 'Einstellungen aktualisieren' : lms ? 'Standardkontakt und Klassen' : 'Standardkontakt'
        }}</UButton
      >
    </div>
    <UAlert
      v-if="notice"
      :color="noticeTone === 'destructive' ? 'error' : 'success'"
      variant="subtle"
      :role="noticeTone === 'destructive' ? 'alert' : 'status'"
      :description="notice"
    />
    <template v-if="current">
      <form class="grid gap-2" @submit.prevent="load({ kind: 'select', id: contact })">
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Standardkontakt für Aufträge</span>
          <USelect
            :model-value="toSelectValue(contact)"
            :items="contactItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            class="w-full"
            @update:model-value="contact = fromSelectValue($event)"
          />
        </label>
        <p v-if="automatic" class="text-xs text-muted">
          Wähle die Person ausdrücklich aus, damit sie auch bei weiteren Kontakten Standard bleibt.
        </p>
        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy || contact === initialContact(current)"
          >
            Standardkontakt speichern
          </UButton>
          <UButton
            v-if="!adding"
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="adding = true"
          >
            Neuen Standardkontakt anlegen
          </UButton>
        </div>
      </form>
      <form
        v-if="adding"
        class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3"
        @submit.prevent="load({ kind: 'create', contact: newContact })"
      >
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Name</span>
          <UInput v-model="newContact.name" required maxlength="120" class="w-full" />
        </label>
        <label class="grid gap-1 text-sm">
          <span class="font-medium">E-Mail</span>
          <UInput v-model="newContact.email" type="email" maxlength="254" class="w-full" />
        </label>
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Telefon</span>
          <UInput v-model="newContact.phone" maxlength="50" class="w-full" />
        </label>
        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy || !newContact.name.trim()"
            >Anlegen und auswählen</UButton
          >
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="adding = false"
            >Abbrechen</UButton
          >
        </div>
      </form>
      <template v-if="lms">
        <div class="grid gap-3 border-t border-hairline pt-4">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h3 class="font-semibold">Klassen</h3>
            <UButton
              v-if="!editing"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="editing = { id: null, name: '', meeting_url: '' }"
            >
              Klasse anlegen
            </UButton>
          </div>
          <SearchField
            v-if="current.classes.length"
            v-model="classSearch"
            label="Klassen durchsuchen"
            placeholder="Klassenname oder Link"
            :disabled="busy"
          />
          <ul v-if="filteredClasses.length" class="divide-y">
            <li
              v-for="row in filteredClasses"
              :key="row.id"
              class="flex flex-wrap items-center justify-between gap-2 py-2.5 wrap-anywhere"
            >
              <div class="flex min-w-0 flex-wrap items-center gap-2">
                <span class="font-medium">{{ row.name }}</span>
                <UBadge v-if="row.meeting_url" color="info" variant="subtle" class="max-w-full truncate">
                  {{ row.meeting_url }}
                </UBadge>
              </div>
              <div class="flex flex-wrap items-center gap-1.5">
                <UButton
                  v-if="row.meeting_url"
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  :icon="copiedClassId === row.id ? 'i-lucide-check' : 'i-lucide-copy'"
                  class="rounded-full"
                  @click="copyMeetingUrl(row.id, row.meeting_url)"
                >
                  {{ copiedClassId === row.id ? 'Kopiert' : 'Teilnahmelink kopieren' }}
                </UButton>
                <UButton
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="busy"
                  @click="editing = { id: row.id, name: row.name, meeting_url: row.meeting_url ?? '' }"
                >
                  Klasse bearbeiten
                </UButton>
              </div>
            </li>
          </ul>
          <p v-else class="text-xs text-muted">Noch keine Klassen angelegt.</p>
          <form
            v-if="editing"
            class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3"
            @submit.prevent="load({ kind: 'class', draft: editing })"
          >
            <label class="grid gap-1 text-sm">
              <span class="font-medium">Klassenname</span>
              <UInput v-model="editing.name" maxlength="100" required class="w-full" />
            </label>
            <label class="grid gap-1 text-sm">
              <span class="font-medium">Teilnahmelink (HTTPS)</span>
              <UInput
                v-model="editing.meeting_url"
                type="url"
                :maxlength="maxMeetingUrlLength"
                class="w-full"
              />
            </label>
            <div class="flex flex-wrap gap-2">
              <UButton type="submit" color="primary" variant="solid" :disabled="busy || !editing.name.trim()"
                >Klasse speichern</UButton
              >
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                :disabled="busy"
                @click="editing = undefined"
                >Abbrechen</UButton
              >
            </div>
          </form>
        </div>
      </template>
    </template>
  </section>
</template>
