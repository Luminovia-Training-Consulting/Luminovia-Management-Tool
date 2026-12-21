<script setup lang="ts">
import { useRoute } from '#app'
import { computed, ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  briefingValues,
  displayedContact,
  readBriefing,
  saveBriefing,
  briefingWebUrl,
  type BriefingValues,
} from '~/lib/job-management'
import type { JobDetail } from '~/lib/jobs'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
const props = defineProps<{ job: JobDetail }>()
const route = useRoute()
const open = ref(route.hash === '#job-briefing')
const values = ref<BriefingValues>()
const saved = ref(false)
const { busy, retry, state, error, data, run } = useScopedAction(
  () => (open.value && !props.job.dispatch_only ? props.job.id : undefined),
  (rpc) => readBriefing(rpc, props.job),
)
const contact = computed(() => (data.value ? displayedContact(data.value) : null))
const link = computed(() => briefingWebUrl(data.value?.reference_url ?? ''))
watch(
  data,
  () => {
    values.value = undefined
    saved.value = false
  },
  { flush: 'sync' },
)
function toggle(e: Event) {
  open.value = (e.currentTarget as HTMLDetailsElement).open
}
function submit() {
  const draft = values.value
  if (!draft) return
  void run(
    (rpc, current, key) => saveBriefing(rpc, props.job, current, draft, key),
    (result) => {
      data.value = result
      values.value = undefined
      saved.value = true
    },
  )
}
</script>
<template>
  <details
    id="job-briefing"
    class="space-y-3 rounded-lg border p-3 text-sm [overflow-wrap:anywhere]"
    :open="open"
    @toggle="toggle"
  >
    <summary class="cursor-pointer font-medium">Hinweise und Kontakt</summary>
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <template v-else>
      <p v-if="saved" role="status">Hinweise gespeichert.</p>
      <template v-if="!values">
        <a
          v-if="link"
          :href="link"
          target="_blank"
          rel="noopener noreferrer"
          class="block text-primary underline"
          >{{ data.reference_label || link }}</a
        >
        <p v-else-if="data.reference_label">{{ data.reference_label }}</p>
        <p v-if="data.reference_description" class="whitespace-pre-wrap">{{ data.reference_description }}</p>
        <address v-if="contact" class="space-y-1 not-italic">
          <strong>{{ contact.name }}</strong>
          <p>{{ contact.email }}</p>
          <p>{{ contact.phone }}</p>
          <p class="whitespace-pre-wrap">{{ contact.description }}</p>
        </address>
        <p v-else-if="data.has_contact">Kontaktdaten werden nach der Auftragsannahme sichtbar.</p>
        <p v-else-if="!link && !data.reference_description">Keine weiteren Hinweise.</p>
        <Button
          v-if="data.can_manage && data.can_edit && job.status !== 'archived'"
          variant="outline"
          @click="values = briefingValues(data)"
          >Hinweise bearbeiten</Button
        >
      </template>
      <form v-else @submit.prevent="submit">
        <fieldset :disabled="busy" class="grid min-w-0 gap-3">
          <label
            >Link<Input v-model="values.reference_url" type="url" maxlength="2048" placeholder="https://"
          /></label>
          <label>Linktext<Input v-model="values.reference_label" maxlength="120" /></label>
          <label>Hinweis<Textarea v-model="values.reference_description" maxlength="4000" /></label>
          <label>Ansprechperson<Input v-model="values.contact_name" maxlength="120" /></label>
          <label>E-Mail<Input v-model="values.contact_email" type="email" maxlength="254" /></label>
          <label>Telefon<Input v-model="values.contact_phone" type="tel" maxlength="50" /></label>
          <label>Erreichbarkeit<Textarea v-model="values.contact_description" maxlength="2000" /></label>
          <label
            >Kontaktdaten anzeigen<Select
              :model-value="values.contact_visibility"
              @update:model-value="
                values.contact_visibility = $event === 'offer_viewers' ? 'offer_viewers' : 'after_claim'
              "
              ><option value="after_claim">Nach Annahme</option>
              <option value="offer_viewers">Für alle mit Angebotszugriff</option></Select
            ></label
          >
          <Button type="submit">Hinweise speichern</Button>
          <Button variant="outline" @click="values = undefined">Abbrechen</Button>
        </fieldset>
      </form>
      <p v-if="error" role="alert">{{ error }}</p>
    </template>
  </details>
</template>
