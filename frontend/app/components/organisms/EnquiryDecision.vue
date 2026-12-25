<script setup lang="ts">
import { computed } from 'vue'
import ReviewStatus from '~/components/molecules/ReviewStatus.vue'
import {
  choices,
  statuses,
  nextEnquiryStatuses,
  enquiryInput,
  type Decision,
  type Enquiry,
  type EnquiryContext,
} from '~/lib/enquiry-desk'
import type { commandFailure } from '~/lib/review-command'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
const props = defineProps<{
  item: Enquiry
  directory: EnquiryContext
  canPlan: boolean
  busy: boolean
  failure?: ReturnType<typeof commandFailure>
  stale: boolean
}>()
const form = defineModel<Decision>({ required: true })
defineEmits<{ close: []; submit: []; reload: [] }>()
const valid = computed(() => !!enquiryInput(props.item, props.directory, props.canPlan, form.value))
const locked = computed(
  () => props.busy || props.stale || !!(props.failure && props.failure.key !== 'invalid'),
)
const staffItems = computed<PortalSelectItem[]>(() => [
  selectItem('Nicht zugewiesen', ''),
  ...props.directory.staff.map((person) => selectItem(person.label, person.id)),
])
const organisationItems = computed<PortalSelectItem[]>(() =>
  props.directory.organisations.map((org) => selectItem(org.label, org.id)),
)
const statusItems = computed<PortalSelectItem[]>(() =>
  nextEnquiryStatuses(props.item.status).map((status) => selectItem(statuses[status], status)),
)
</script>
<template>
  <UModal
    open
    :title="choices[form.action]"
    :description="item.payload.company_name + ' · ' + item.payload.topic"
    :dismissible="!busy"
    :ui="{ content: 'max-h-[92dvh] w-[min(40rem,calc(100%-2rem))] max-w-2xl' }"
    @update:open="
      (open) => {
        if (!open && !busy) $emit('close')
      }
    "
  >
    <template #close="{ ui }">
      <UButton
        type="button"
        icon="i-lucide-x"
        color="neutral"
        variant="ghost"
        square
        aria-label="Schließen"
        :disabled="busy"
        :class="ui.close({ class: 'rounded-full' })"
      />
    </template>
    <template #body>
      <form
        id="enquiry-decision"
        class="grid gap-4"
        @submit.prevent="valid && !busy && !stale && $emit('submit')"
      >
        <p v-if="stale" role="alert">
          Diese Anfrage wurde geändert. Prüfe den aktuellen Stand vor der nächsten Aktion.
        </p>
        <UFormField v-if="form.action === 'assign'" label="Zuständig" name="enquiry-assign">
          <USelect
            :model-value="toSelectValue(form.value)"
            :items="staffItems"
            value-key="value"
            label-key="label"
            :disabled="locked"
            class="w-full"
            @update:model-value="form.value = fromSelectValue($event)"
          />
        </UFormField>
        <UFormField
          v-if="form.action === 'link_customer'"
          label="Unternehmen"
          name="enquiry-customer"
          required
        >
          <USelect
            :model-value="form.value || undefined"
            :items="organisationItems"
            value-key="value"
            label-key="label"
            placeholder="Unternehmen wählen"
            required
            :disabled="locked"
            class="w-full"
            @update:model-value="form.value = fromSelectValue($event)"
          />
        </UFormField>
        <UFormField v-if="form.action === 'status'" label="Neuer Status" name="enquiry-status" required>
          <USelect
            :model-value="form.value || undefined"
            :items="statusItems"
            value-key="value"
            label-key="label"
            required
            :disabled="locked"
            class="w-full"
            @update:model-value="form.value = fromSelectValue($event)"
          />
        </UFormField>
        <p v-if="form.action === 'unlink_course'">
          Die Zuordnung zum Kurs wird entfernt. Der Kurs bleibt bestehen.
        </p>
        <p v-if="form.action === 'create_customer'">
          Das Unternehmen und die Kontaktperson werden mit den Angaben dieser Anfrage angelegt. Prüfe zuerst,
          ob das Unternehmen schon existiert.
        </p>
        <p v-if="form.action === 'convert'">
          Die Anfrage wird in einen bearbeitbaren Entwurf übernommen. Prüfe dort Termine und Kursdaten vor dem
          Anlegen.
        </p>
        <UFormField
          v-if="['status', 'note', 'unlink_course'].includes(form.action)"
          :label="form.action === 'note' ? 'Interne Notiz' : 'Begründung'"
          name="enquiry-note"
          required
        >
          <UTextarea v-model="form.note" :disabled="locked" maxlength="4000" required class="w-full" />
        </UFormField>
        <ReviewStatus :failure="failure" :busy="busy" @reload="$emit('reload')" />
      </form>
    </template>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('close')"
        >
          Abbrechen
        </UButton>
        <UButton v-if="stale" class="rounded-full" :disabled="busy" @click="$emit('reload')">
          Aktualisieren
        </UButton>
        <UButton
          v-else
          type="submit"
          form="enquiry-decision"
          class="rounded-full"
          :disabled="!valid || busy || (locked && failure?.key !== 'uncertain')"
        >
          {{ failure?.key === 'uncertain' ? 'Erneut versuchen' : choices[form.action] }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
