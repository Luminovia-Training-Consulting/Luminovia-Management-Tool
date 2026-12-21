<script setup lang="ts">
import { ref, shallowRef, onScopeDispose, computed } from 'vue'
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
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
const props = defineProps<{ ctx: CompanyContext; company: Company }>()
const emit = defineEmits<{ changed: [] }>()
const { capabilities } = useInstallation()
const lms = computed(() => !!capabilities.value?.lms && !capabilities.value.academy)
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
const current = shallowRef<Dispatch>(),
  editing = ref<ClassDraft>(),
  adding = ref(false)
const contact = ref(''),
  newContact = ref({ name: '', phone: '', email: '' }),
  busy = ref(false),
  notice = ref('')
const automatic = computed(() =>
  current.value?.contact_source === 'company_single'
    ? current.value.contacts.find((row) => row.id === current.value?.contact_id)
    : undefined,
)
async function load(action?: DispatchAction) {
  if (busy.value) return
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
    if (action) notice.value = 'Einstellung gespeichert.'
    if (action?.kind === 'create') emit('changed')
  } catch (error) {
    if (error instanceof Error && error.message === 'meeting')
      notice.value = 'Bitte einen gültigen HTTPS-Link zur Teilnahme eingeben.'
    else {
      current.value = undefined
      notice.value = 'Keine Bestätigung. Bitte den aktuellen Stand erneut abrufen.'
    }
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-3 border-t pt-3 text-sm">
    <Button variant="outline" :disabled="busy" @click="load()">{{
      current ? 'Einstellungen aktualisieren' : lms ? 'Standardkontakt und Klassen' : 'Standardkontakt'
    }}</Button>
    <p v-if="notice" role="status">{{ notice }}</p>
    <template v-if="current">
      <form class="grid gap-2" @submit.prevent="load({ kind: 'select', id: contact })">
        <label
          >Standardkontakt für Aufträge<Select v-model="contact" :disabled="busy"
            ><option value="">
              {{ automatic ? 'Automatisch · ' + automatic.name : 'Kein Standardkontakt' }}
            </option>
            <option v-for="row in current.contacts" :key="row.id" :value="row.id">
              {{ row.name }} {{ row.email ? ' · ' + row.email : '' }}
            </option>
            <option v-if="automatic" value="none">Keinen Standardkontakt verwenden</option></Select
          ></label
        >
        <p v-if="automatic">
          Wähle die Person ausdrücklich aus, damit sie auch bei weiteren Kontakten Standard bleibt.
        </p>
        <Button type="submit" :disabled="busy || contact === initialContact(current)"
          >Standardkontakt speichern</Button
        >
      </form>
      <Button v-if="!adding" variant="outline" :disabled="busy" @click="adding = true"
        >Neuen Standardkontakt anlegen</Button
      >
      <form v-else class="grid gap-2" @submit.prevent="load({ kind: 'create', contact: newContact })">
        <label>Name<Input v-model="newContact.name" required maxlength="120" /></label>
        <label>E-Mail<Input v-model="newContact.email" type="email" maxlength="254" /></label>
        <label>Telefon<Input v-model="newContact.phone" maxlength="50" /></label>
        <Button type="submit" :disabled="busy || !newContact.name.trim()">Anlegen und auswählen</Button>
        <Button variant="ghost" :disabled="busy" @click="adding = false">Abbrechen</Button>
      </form>
      <template v-if="lms">
        <h3 class="font-semibold">Klassen</h3>
        <ul class="divide-y">
          <li
            v-for="row in current.classes"
            :key="row.id"
            class="flex flex-wrap items-center justify-between gap-2 py-2 wrap-anywhere"
          >
            {{ row.name
            }}<Button
              size="sm"
              variant="outline"
              :disabled="busy"
              @click="editing = { id: row.id, name: row.name, meeting_url: row.meeting_url ?? '' }"
              >Klasse bearbeiten</Button
            >
          </li>
        </ul>
        <Button
          v-if="!editing"
          variant="outline"
          :disabled="busy"
          @click="editing = { id: null, name: '', meeting_url: '' }"
          >Klasse anlegen</Button
        >
        <form v-else class="grid gap-2" @submit.prevent="load({ kind: 'class', draft: editing })">
          <label>Klassenname<Input v-model="editing.name" maxlength="100" required /></label>
          <label
            >Teilnahmelink (HTTPS)<Input
              v-model="editing.meeting_url"
              type="url"
              :maxlength="maxMeetingUrlLength"
          /></label>
          <Button type="submit" :disabled="busy || !editing.name.trim()">Klasse speichern</Button>
          <Button variant="ghost" :disabled="busy" @click="editing = undefined">Abbrechen</Button>
        </form>
      </template>
    </template>
  </section>
</template>
