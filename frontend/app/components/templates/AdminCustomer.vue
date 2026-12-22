<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import { adminFailure, type AdminContext } from '~/lib/admin'
import {
  type Setup,
  readCustomer,
  customerCompanies,
  parseCustomerDraft,
  readCustomerFile,
  customerIssue,
  saveCustomer,
} from '~/lib/admin-brand'
import { assertCurrent } from '~/lib/portal-setup'
import { saveBlob } from '~/lib/document-download'
import Alert from '~/components/ui/Alert.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext }>()
const companies = shallowRef<Awaited<ReturnType<typeof customerCompanies>>>()
const id = ref('')
const current = shallowRef<Setup>()
const draft = ref('')
const proposal = shallowRef<ReturnType<typeof parseCustomerDraft>>()
const failed = ref<'unavailable' | 'denied'>()
const busy = ref(false)
const message = ref('')
const retry = ref(0)
watch(
  [id, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
    failed.value = undefined
    current.value = proposal.value = undefined
    draft.value = message.value = ''
    try {
      if (!companies.value) companies.value = await customerCompanies(ctx)
      if (!id.value || ctx.signal.aborted) return
      const result = await readCustomer(ctx, id.value)
      if (ctx.signal.aborted) return
      current.value = result
      draft.value = result.settings ? JSON.stringify(result.settings, null, 2) : ''
    } catch (cause) {
      if (!ctx.signal.aborted) failed.value = adminFailure(cause)
    }
  },
  { immediate: true },
)
async function inspect(file?: File) {
  if (!current.value || busy.value) return
  busy.value = true
  message.value = ''
  try {
    const next = file ? await readCustomerFile(file) : parseCustomerDraft(draft.value)
    await assertCurrent(props.ctx.client, props.ctx.session)
    props.ctx.signal.throwIfAborted()
    if (file) draft.value = JSON.stringify(next, null, 2)
    proposal.value = next
  } catch (cause) {
    message.value = customerIssue(cause)
  } finally {
    busy.value = false
  }
}
async function submit() {
  if (!current.value || busy.value) return
  message.value = ''
  if (!proposal.value) return inspect()
  busy.value = true
  try {
    current.value = await saveCustomer(props.ctx, id.value, current.value, proposal.value)
    draft.value = JSON.stringify(current.value.settings, null, 2)
    message.value = 'Entwurf gespeichert.'
  } catch (cause) {
    message.value = customerIssue(cause)
  } finally {
    proposal.value = undefined
    busy.value = false
  }
}
async function download() {
  const selected = id.value
  const snapshot = current.value
  if (busy.value || !selected || !snapshot?.settings) return
  busy.value = true
  try {
    const confirmed = await readCustomer(props.ctx, selected)
    if (!confirmed.settings || confirmed.revision !== snapshot.revision) throw new Error('changed')
    await assertCurrent(props.ctx.client, props.ctx.session)
    props.ctx.signal.throwIfAborted()
    if (selected !== id.value || snapshot !== current.value) throw new Error('changed')
    saveBlob(
      new Blob([JSON.stringify(confirmed.settings, null, 2)], { type: 'application/json' }),
      'Kundeneinrichtung.json',
    )
  } catch (cause) {
    message.value = 'EXPORT_FAILED · ' + customerIssue(cause)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      title="White-Label-Einrichtung"
      description="Ein Entwurf speichert die Einrichtung beim ausgewählten Unternehmen. Er startet keine Installation und versendet keine Einladung."
    />
    <label v-if="companies" class="grid gap-1 text-sm font-medium"
      >Unternehmen<Select v-model="id" :disabled="busy"
        ><option value="">Bitte auswählen</option>
        <option v-for="company in companies" :key="company.id" :value="company.id">
          {{ company.name }}
        </option></Select
      ></label
    >
    <AsyncState v-if="failed" :state="failed" @retry="retry++" />
    <AsyncState v-else-if="!companies || (id && !current)" state="loading" />
    <Card v-else-if="current" accent="lilac" class="grid min-w-0 gap-3 rounded-2xl p-4">
      <strong class="font-display text-base font-semibold tabular-nums"
        >Einrichtungsentwurf · Revision {{ current.revision }}</strong
      >
      <p class="text-sm text-muted-foreground">
        Die E-Mail-Adresse der ersten Administration muss als Unternehmenskontakt hinterlegt sein. Keine
        Passwörter oder Schlüssel eingeben.
      </p>
      <FilePicker
        v-if="!proposal"
        label="JSON-Entwurf auswählen und prüfen"
        accept=".json,application/json"
        :disabled="busy"
        @select="inspect"
      />
      <label v-if="!proposal" class="grid gap-1 text-sm font-medium"
        >JSON-Entwurf<Textarea
          v-model="draft"
          rows="16"
          maxlength="65536"
          spellcheck="false"
          :disabled="busy"
      /></label>
      <p v-else class="text-sm tabular-nums wrap-anywhere">
        {{ proposal.legal_customer_name }} · {{ proposal.target.portal_origin }} ·
        {{ proposal.initial_administrator.email }} · {{ proposal.licence.limits.seat_count }} Plätze
      </p>
      <Alert v-if="message" tone="info">{{ message }}</Alert>
      <div class="flex flex-wrap gap-2">
        <Button shape="pill" :disabled="!draft || busy" @click="submit">{{
          proposal ? 'Entwurf bestätigen' : 'Entwurf prüfen'
        }}</Button>
        <Button v-if="proposal" variant="outline" shape="pill" :disabled="busy" @click="proposal = undefined"
          >Abbrechen</Button
        >
        <Button v-if="current.settings" variant="outline" shape="pill" :disabled="busy" @click="download"
          >Gespeichertes JSON laden</Button
        >
        <Button variant="tinted" shape="pill" :disabled="busy" @click="retry++">Neu laden</Button>
      </div>
    </Card>
  </section>
</template>
