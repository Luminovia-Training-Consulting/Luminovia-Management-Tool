<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue'
import { editFields, freshFields, saveCompanyFields, type CompanyDraft } from '~/lib/company-edits'
import type { CompanyContext, Company, CompanyContact } from '~/lib/company-directory'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: CompanyContext; company?: Company; person?: CompanyContact | null }>()
const emit = defineEmits<{ cancel: []; saved: [id: string] }>()
const original = shallowRef<CompanyDraft>()
const draft = ref(editFields())
const failed = ref(false)
const busy = ref(false)
const error = ref('')
const retry = ref(0)
let context: CompanyContext | undefined
watch(
  [() => props.ctx, () => props.company, () => props.person, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
    context = ctx
    original.value = undefined
    failed.value = false
    busy.value = false
    error.value = ''
    try {
      const snapshot =
        props.person === null ? editFields() : await freshFields(ctx, props.company, props.person)
      if (ctx.signal.aborted) return
      original.value = snapshot
      draft.value = { ...snapshot }
    } catch {
      if (!ctx.signal.aborted) failed.value = true
    }
  },
  { immediate: true },
)
async function submit() {
  const ctx = context
  if (!ctx || ctx.signal.aborted || busy.value || !original.value) return
  busy.value = true
  error.value = ''
  try {
    const saved = await saveCompanyFields(ctx, draft.value, original.value, props.company, props.person)
    if (!ctx.signal.aborted) emit('saved', saved)
  } catch (cause) {
    if (!ctx.signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'changed'
          ? 'Daten wurden geändert. Schließe das Formular und prüfe den aktuellen Stand.'
          : 'Speichern nicht bestätigt. Bitte prüfe die Eingaben und den aktuellen Stand.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <form class="grid min-w-0 gap-3 text-sm" @submit.prevent="submit">
    <h3 class="font-semibold">
      {{ person !== undefined ? 'Ansprechperson' : 'Unternehmen' }}
      {{ person || (person === undefined && company) ? 'bearbeiten' : 'anlegen' }}
    </h3>
    <AsyncState v-if="failed" state="unavailable" @retry="retry++" />
    <AsyncState v-else-if="!original" state="loading" />
    <fieldset v-else class="grid min-w-0 gap-3" :disabled="busy">
      <label>Name<Input v-model="draft.name" :maxlength="person === undefined ? 200 : 120" required /></label>
      <template v-if="person !== undefined">
        <label>Position<Input v-model="draft.position" maxlength="120" /></label>
        <label>E-Mail-Adresse<Input v-model="draft.email" type="email" maxlength="254" /></label>
        <label>Telefon<Input v-model="draft.phone" type="tel" maxlength="50" /></label>
      </template>
      <template v-else>
        <label>Ort<Input v-model="draft.city" maxlength="120" /></label>
        <label>Land<Input v-model="draft.country" maxlength="100" /></label>
        <label>Branche<Input v-model="draft.industry" maxlength="120" /></label>
        <label>Zeitzone<Input v-model="draft.time_zone" required /></label>
        <label>Schlagwörter, mit Komma getrennt<Input v-model="draft.tags" maxlength="1200" /></label>
      </template>
      <label
        >Interne Notizen<Textarea v-model="draft.notes" :maxlength="person === undefined ? 8000 : 4000"
      /></label>
      <label
        >Status<Select
          :model-value="draft.archived ? 'archived' : 'active'"
          @update:model-value="draft.archived = $event === 'archived'"
          ><option value="active">Aktiv</option>
          <option value="archived">Gesperrt / Archiviert</option></Select
        ></label
      >
    </fieldset>
    <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    <div class="flex flex-wrap gap-2">
      <Button type="submit" :disabled="busy || !original">Speichern</Button
      ><Button variant="outline" :disabled="busy" @click="emit('cancel')">Abbrechen</Button>
    </div>
  </form>
</template>
