<script setup lang="ts">
import { computed } from 'vue'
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
import Dialog from '~/components/ui/Dialog.vue'
import ReviewStatus from '~/components/molecules/ReviewStatus.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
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
</script>
<template>
  <Dialog
    open
    :title="choices[form.action]"
    :description="item.payload.company_name + ' · ' + item.payload.topic"
    class="max-h-[92dvh] w-[min(40rem,calc(100%-2rem))]"
    @update:open="
      (open) => {
        if (!open && !busy) $emit('close')
      }
    "
  >
    <form
      id="enquiry-decision"
      class="grid gap-4"
      @submit.prevent="valid && !busy && !stale && $emit('submit')"
    >
      <p v-if="stale" role="alert">
        Diese Anfrage wurde geändert. Prüfe den aktuellen Stand vor der nächsten Aktion.
      </p>
      <FieldLabel v-if="form.action === 'assign'" label="Zuständig">
        <Select v-model="form.value" :disabled="locked"
          ><option value="">Nicht zugewiesen</option>
          <option v-for="person in directory.staff" :key="person.id" :value="person.id">
            {{ person.label }}
          </option></Select
        >
      </FieldLabel>
      <FieldLabel v-if="form.action === 'link_customer'" label="Unternehmen">
        <Select v-model="form.value" required :disabled="locked"
          ><option value="">Unternehmen wählen</option>
          <option v-for="org in directory.organisations" :key="org.id" :value="org.id">
            {{ org.label }}
          </option></Select
        >
      </FieldLabel>
      <FieldLabel v-if="form.action === 'status'" label="Neuer Status">
        <Select v-model="form.value" required :disabled="locked"
          ><option v-for="status in nextEnquiryStatuses(item.status)" :key="status" :value="status">
            {{ statuses[status] }}
          </option></Select
        >
      </FieldLabel>
      <p v-if="form.action === 'unlink_course'">
        Die Zuordnung zum Kurs wird entfernt. Der Kurs bleibt bestehen.
      </p>
      <p v-if="form.action === 'create_customer'">
        Das Unternehmen und die Kontaktperson werden mit den Angaben dieser Anfrage angelegt. Prüfe zuerst, ob
        das Unternehmen schon existiert.
      </p>
      <p v-if="form.action === 'convert'">
        Die Anfrage wird in einen bearbeitbaren Entwurf übernommen. Prüfe dort Termine und Kursdaten vor dem
        Anlegen.
      </p>
      <FieldLabel
        v-if="['status', 'note', 'unlink_course'].includes(form.action)"
        :label="form.action === 'note' ? 'Interne Notiz' : 'Begründung'"
      >
        <Textarea v-model="form.note" :disabled="locked" maxlength="4000" required />
      </FieldLabel>
      <ReviewStatus :failure="failure" :busy="busy" @reload="$emit('reload')" />
    </form>
    <template #footer
      ><div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" shape="pill" :disabled="busy" @click="$emit('close')">Abbrechen</Button>
        <Button v-if="stale" shape="pill" :disabled="busy" @click="$emit('reload')">Aktualisieren</Button>
        <Button
          v-else
          type="submit"
          form="enquiry-decision"
          shape="pill"
          :disabled="!valid || busy || (locked && failure?.key !== 'uncertain')"
          >{{ failure?.key === 'uncertain' ? 'Erneut versuchen' : choices[form.action] }}</Button
        >
      </div></template
    >
  </Dialog>
</template>
