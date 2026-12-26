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
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
const props = defineProps<{ job: JobDetail }>()
const visibilityItems: PortalSelectItem[] = [
  selectItem('Nach Annahme', 'after_claim'),
  selectItem('Für alle mit Angebotszugriff', 'offer_viewers'),
]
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
function toggle(value: boolean) {
  open.value = value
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
  <PortalDisclosure
    id="job-briefing"
    :open="open"
    label="Hinweise und Kontakt"
    class="rounded-lg text-sm [overflow-wrap:anywhere]"
    content-class="space-y-3"
    @toggle="toggle"
  >
    <p v-if="job.dispatch_only" class="text-muted">Für reine Dispositionsansichten nicht verfügbar.</p>
    <AsyncState v-else-if="!data" :state="state" @retry="retry++" />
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
        <UButton
          v-if="data.can_manage && data.can_edit && job.status !== 'archived'"
          color="neutral"
          variant="outline"
          @click="values = briefingValues(data)"
          >Hinweise bearbeiten</UButton
        >
      </template>
      <form v-else @submit.prevent="submit">
        <fieldset :disabled="busy" class="grid min-w-0 gap-3">
          <label
            >Link<UInput
              v-model="values.reference_url"
              type="url"
              class="w-full"
              :maxlength="2048"
              placeholder="https://"
          /></label>
          <label>Linktext<UInput v-model="values.reference_label" class="w-full" :maxlength="120" /></label>
          <label
            >Hinweis<UTextarea v-model="values.reference_description" class="w-full" :maxlength="4000"
          /></label>
          <label
            >Ansprechperson<UInput v-model="values.contact_name" class="w-full" :maxlength="120"
          /></label>
          <label
            >E-Mail<UInput v-model="values.contact_email" type="email" class="w-full" :maxlength="254"
          /></label>
          <label
            >Telefon<UInput v-model="values.contact_phone" type="tel" class="w-full" :maxlength="50"
          /></label>
          <label
            >Erreichbarkeit<UTextarea v-model="values.contact_description" class="w-full" :maxlength="2000"
          /></label>
          <label
            >Kontaktdaten anzeigen<USelect
              :model-value="values.contact_visibility"
              :items="visibilityItems"
              value-key="value"
              label-key="label"
              class="w-full"
              @update:model-value="
                values.contact_visibility = $event === 'offer_viewers' ? 'offer_viewers' : 'after_claim'
              "
          /></label>
          <UButton type="submit">Hinweise speichern</UButton>
          <UButton type="button" color="neutral" variant="outline" @click="values = undefined"
            >Abbrechen</UButton
          >
        </fieldset>
      </form>
      <p v-if="error" role="alert">{{ error }}</p>
    </template>
  </PortalDisclosure>
</template>
