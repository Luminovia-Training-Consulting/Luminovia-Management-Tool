<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  actions,
  adminOverrideTransitions,
  needsAdminOverride,
  priorities,
  relations,
  states,
  supportReasonPresets,
  transitions,
  type Action,
  type SupportContext,
  type SupportTicket,
  type TicketEdit,
} from '~/lib/support'
import { acceptedFiles } from '~/lib/document-upload'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'

const props = defineProps<{
  action: Action
  reviewed: SupportTicket
  edit: TicketEdit
  context: SupportContext
  staff: boolean
  isAdmin?: boolean
  busy: boolean
  loading: boolean
  stale: boolean
  file?: File
}>()

const emit = defineEmits<{
  'update:edit': [value: TicketEdit]
  selectFile: [file: File]
  submit: []
  cancel: []
}>()

const deleteConfirmed = ref(false)
watch([() => props.action, () => props.reviewed.version], () => {
  deleteConfirmed.value = false
})

const staffReplyPresets = [
  'Vielen Dank für deine Nachricht. Wir prüfen das Anliegen und melden uns kurzfristig.',
  'Wir benötigen noch einen Screenshot oder die betroffene Kurs-ID, um weiterzuhelfen.',
  'Das Problem wurde behoben. Bitte prüfe, ob nun alles wie erwartet funktioniert.',
] as const

const internalNotePresets = [
  'Rückmeldung vom Fachbereich angefragt.',
  'Mit Verlauf abgeglichen, weiter in Beobachtung.',
] as const

const statusChoices = computed(() => {
  const normal = transitions[props.reviewed.status].map((status) => ({ status, override: false }))
  if (!props.staff || !props.isAdmin) return normal
  const overrides = adminOverrideTransitions[props.reviewed.status].map((status) => ({
    status,
    override: true,
  }))
  return [...normal, ...overrides]
})
const selectedStatusIsOverride = computed(
  () => props.action === 'status' && needsAdminOverride(props.reviewed.status, props.edit.status),
)

function patch(update: Partial<TicketEdit>) {
  emit('update:edit', { ...props.edit, ...update })
}

function insertPreset(text: string) {
  const current = props.edit.body.trimEnd()
  const next = current ? `${current}\n\n${text}` : text
  if (next.length <= 12000) patch({ body: next })
}

function applyReasonPreset(text: string) {
  patch({ reason: text })
}

function patchRelation(key: (typeof relations)[number][0], value: string | undefined) {
  const next = { ...props.edit }
  next[key] = value ?? ''
  emit('update:edit', next)
}
</script>
<template>
  <form class="grid min-w-0 gap-3" @submit.prevent="emit('submit')">
    <strong>{{ actions[action] }} · Version {{ reviewed.version }}</strong>
    <p v-if="stale" role="alert" class="text-danger">
      Das Ticket hat sich geändert. Sichere deinen Entwurf und öffne die Aktion nach Prüfung des neuen Stands
      erneut.
    </p>
    <template v-if="action === 'reply' || action === 'internal_note'">
      <div
        v-if="(action === 'reply' && staff) || action === 'internal_note'"
        class="flex flex-wrap items-center gap-1.5"
        role="group"
        aria-label="Textbausteine"
      >
        <span class="text-xs font-medium text-muted-foreground">Vorlagen:</span>
        <Button
          v-for="preset in action === 'reply' ? staffReplyPresets : internalNotePresets"
          :key="preset"
          type="button"
          size="sm"
          shape="pill"
          variant="outline"
          class="h-auto px-2.5 py-1 text-left text-xs whitespace-normal"
          :disabled="busy"
          @click="insertPreset(preset)"
        >
          {{ preset }}
        </Button>
      </div>
      <label class="grid gap-1 text-sm font-medium"
        >{{ action === 'reply' ? 'Öffentliche Antwort' : 'Nur für das Supportteam'
        }}<Textarea
          :model-value="edit.body"
          required
          maxlength="12000"
          rows="5"
          :disabled="busy"
          @update:model-value="patch({ body: $event ?? '' })"
      /></label>
    </template>
    <template v-if="action === 'status' || action === 'reopen'">
      <label v-if="action === 'status'" class="grid gap-1 text-sm font-medium"
        >Neuer Status<Select
          :model-value="edit.status"
          :disabled="busy"
          @update:model-value="patch({ status: $event ?? '' })"
          ><option v-for="option in statusChoices" :key="option.status" :value="option.status">
            {{ states[option.status] }}{{ option.override ? ' (Admin-Überschreibung)' : '' }}
          </option></Select
        ></label
      >
      <Alert v-if="selectedStatusIsOverride" tone="warning">
        Dieser direkte Statuswechsel überspringt Zwischenschritte (Admin-Überschreibung). Bitte Begründung
        angeben.
      </Alert>
      <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Begründungsvorlagen">
        <span class="text-xs font-medium text-muted-foreground">Vorlagen:</span>
        <Button
          v-for="preset in supportReasonPresets"
          :key="preset"
          type="button"
          size="sm"
          shape="pill"
          variant="outline"
          class="h-auto px-2.5 py-1 text-xs"
          :disabled="busy"
          @click="applyReasonPreset(preset)"
        >
          {{ preset }}
        </Button>
      </div>
      <label class="grid gap-1 text-sm font-medium"
        >Begründung<Textarea
          :model-value="edit.reason"
          maxlength="2000"
          required
          :disabled="busy"
          @update:model-value="patch({ reason: $event ?? '' })"
      /></label>
    </template>
    <label v-if="action === 'assign'" class="grid gap-1 text-sm font-medium"
      >Zuständig<Select
        :model-value="edit.assignee"
        :disabled="busy"
        @update:model-value="patch({ assignee: $event ?? '' })"
        ><option value="">Nicht zugewiesen</option>
        <option v-for="person in context.staff" :key="person.id" :value="person.id">
          {{ person.name }}
        </option></Select
      ></label
    >
    <label v-if="action === 'priority'" class="grid gap-1 text-sm font-medium"
      >Priorität<Select
        :model-value="edit.priority"
        :disabled="busy"
        @update:model-value="patch({ priority: $event ?? '' })"
        ><option v-for="(label, key) in priorities" :key="key" :value="key">{{ label }}</option></Select
      ></label
    >
    <template v-if="action === 'links'"
      ><label v-for="[key, source, label] in relations" :key="key" class="grid gap-1 text-sm font-medium"
        >{{ label
        }}<Select :model-value="edit[key]" :disabled="busy" @update:model-value="patchRelation(key, $event)"
          ><option value="">Keine Verknüpfung</option>
          <option v-for="item in context[source]" :key="item.id" :value="item.id">
            {{ item.label }}
          </option></Select
        ></label
      ></template
    >
    <template v-if="action === 'attach'">
      <FilePicker
        label="Anhang auswählen"
        :accept="acceptedFiles"
        :disabled="busy"
        @select="emit('selectFile', $event)"
      />
      <p v-if="file">{{ file.name }}</p>
      <p class="text-sm">
        Die Datei wird unter deinen persönlichen Materialien gespeichert und anschließend mit dem Ticket
        verknüpft.
      </p>
      <Button
        v-if="staff"
        :aria-pressed="edit.internal"
        variant="outline"
        :disabled="busy"
        @click="patch({ internal: !edit.internal })"
        >{{ edit.internal ? 'Nur für das Supportteam' : 'Für alle Ticketbeteiligten' }}</Button
      >
    </template>
    <template v-if="action === 'delete'">
      <Alert tone="destructive">
        Das Ticket sowie alle zugehörigen Nachrichten, Anhänge und Verlaufsdaten werden unwiderruflich
        gelöscht. Es gibt keinen Papierkorb.
      </Alert>
      <label class="grid gap-1 text-sm font-medium"
        >Begründung (mindestens 5 Zeichen)<Textarea
          :model-value="edit.reason"
          minlength="5"
          maxlength="2000"
          required
          :disabled="busy"
          @update:model-value="patch({ reason: $event ?? '' })"
      /></label>
      <Checkbox v-model="deleteConfirmed" :disabled="busy">Endgültige Löschung bestätigen</Checkbox>
    </template>
    <div class="flex flex-wrap gap-2">
      <Button
        type="submit"
        :variant="action === 'delete' ? 'destructive' : 'default'"
        :disabled="
          busy ||
          loading ||
          stale ||
          ((action === 'reply' || action === 'internal_note') && !edit.body.trim()) ||
          ((action === 'status' || action === 'reopen') && !edit.reason.trim()) ||
          (action === 'attach' && !file) ||
          (action === 'delete' && (!deleteConfirmed || edit.reason.trim().length < 5))
        "
        >{{
          action === 'reply'
            ? 'Antwort senden'
            : action === 'internal_note'
              ? 'Interne Notiz speichern'
              : action === 'delete'
                ? 'Ticket endgültig löschen'
                : 'Änderung bestätigen'
        }}</Button
      >
      <Button variant="outline" :disabled="busy" @click="emit('cancel')">Abbrechen</Button>
    </div>
  </form>
</template>
