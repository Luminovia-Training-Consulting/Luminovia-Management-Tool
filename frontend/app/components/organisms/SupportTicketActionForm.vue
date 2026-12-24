<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { acceptedFiles } from '~/lib/document-upload'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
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
const statusItems = computed(() =>
  statusChoices.value.map((option) =>
    selectItem(`${states[option.status]}${option.override ? ' (Admin-Überschreibung)' : ''}`, option.status),
  ),
)
const assigneeItems = computed(() => [
  selectItem('Nicht zugewiesen', ''),
  ...props.context.staff.map((person) => selectItem(person.name, person.id)),
])
const priorityItems = Object.entries(priorities).map(([key, label]) => selectItem(label, key))
function relationItems(source: (typeof relations)[number][1]) {
  return [
    selectItem('Keine Verknüpfung', ''),
    ...props.context[source].map((item) => selectItem(item.label, item.id)),
  ]
}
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

function patchRelation(key: (typeof relations)[number][0], value: unknown) {
  const next = { ...props.edit }
  next[key] = fromSelectValue(value)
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
        <UButton
          v-for="preset in action === 'reply' ? staffReplyPresets : internalNotePresets"
          :key="preset"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="h-auto rounded-full px-2.5 py-1 text-left text-xs whitespace-normal"
          :disabled="busy"
          @click="insertPreset(preset)"
        >
          {{ preset }}
        </UButton>
      </div>
      <label class="grid gap-1 text-sm font-medium"
        >{{ action === 'reply' ? 'Öffentliche Antwort' : 'Nur für das Supportteam'
        }}<UTextarea
          :model-value="edit.body"
          required
          :maxlength="12000"
          :rows="5"
          :disabled="busy"
          class="w-full"
          @update:model-value="patch({ body: String($event ?? '') })"
      /></label>
    </template>
    <template v-if="action === 'status' || action === 'reopen'">
      <label v-if="action === 'status'" class="grid gap-1 text-sm font-medium"
        >Neuer Status<USelect
          :model-value="toSelectValue(edit.status)"
          :items="statusItems"
          value-key="value"
          label-key="label"
          :disabled="busy"
          class="w-full"
          @update:model-value="patch({ status: fromSelectValue($event) })"
      /></label>
      <UAlert
        v-if="selectedStatusIsOverride"
        color="warning"
        variant="subtle"
        role="status"
        description="Dieser direkte Statuswechsel überspringt Zwischenschritte (Admin-Überschreibung). Bitte Begründung angeben."
      />
      <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Begründungsvorlagen">
        <span class="text-xs font-medium text-muted-foreground">Vorlagen:</span>
        <UButton
          v-for="preset in supportReasonPresets"
          :key="preset"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="h-auto rounded-full px-2.5 py-1 text-xs"
          :disabled="busy"
          @click="applyReasonPreset(preset)"
        >
          {{ preset }}
        </UButton>
      </div>
      <label class="grid gap-1 text-sm font-medium"
        >Begründung<UTextarea
          :model-value="edit.reason"
          :maxlength="2000"
          required
          :disabled="busy"
          class="w-full"
          @update:model-value="patch({ reason: String($event ?? '') })"
      /></label>
    </template>
    <label v-if="action === 'assign'" class="grid gap-1 text-sm font-medium"
      >Zuständig<USelect
        :model-value="toSelectValue(edit.assignee)"
        :items="assigneeItems"
        value-key="value"
        label-key="label"
        :disabled="busy"
        class="w-full"
        @update:model-value="patch({ assignee: fromSelectValue($event) })"
    /></label>
    <label v-if="action === 'priority'" class="grid gap-1 text-sm font-medium"
      >Priorität<USelect
        :model-value="toSelectValue(edit.priority)"
        :items="priorityItems"
        value-key="value"
        label-key="label"
        :disabled="busy"
        class="w-full"
        @update:model-value="patch({ priority: fromSelectValue($event) })"
    /></label>
    <template v-if="action === 'links'"
      ><label v-for="[key, source, label] in relations" :key="key" class="grid gap-1 text-sm font-medium"
        >{{ label
        }}<USelect
          :model-value="toSelectValue(edit[key])"
          :items="relationItems(source)"
          value-key="value"
          label-key="label"
          :disabled="busy"
          class="w-full"
          @update:model-value="patchRelation(key, $event)"
      /></label>
    </template>
    <template v-if="action === 'attach'">
      <PortalFilePicker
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
      <UButton
        v-if="staff"
        type="button"
        :aria-pressed="edit.internal"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="patch({ internal: !edit.internal })"
        >{{ edit.internal ? 'Nur für das Supportteam' : 'Für alle Ticketbeteiligten' }}</UButton
      >
    </template>
    <template v-if="action === 'delete'">
      <UAlert
        color="error"
        variant="subtle"
        role="alert"
        description="Das Ticket sowie alle zugehörigen Nachrichten, Anhänge und Verlaufsdaten werden unwiderruflich gelöscht. Es gibt keinen Papierkorb."
      />
      <label class="grid gap-1 text-sm font-medium"
        >Begründung (mindestens 5 Zeichen)<UTextarea
          :model-value="edit.reason"
          :minlength="5"
          :maxlength="2000"
          required
          :disabled="busy"
          class="w-full"
          @update:model-value="patch({ reason: String($event ?? '') })"
      /></label>
      <UCheckbox
        :model-value="deleteConfirmed"
        :disabled="busy"
        label="Endgültige Löschung bestätigen"
        @update:model-value="deleteConfirmed = $event === true"
      />
    </template>
    <div class="flex flex-wrap gap-2">
      <UButton
        type="submit"
        :color="action === 'delete' ? 'error' : 'primary'"
        variant="solid"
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
        }}</UButton
      >
      <UButton type="button" color="neutral" variant="outline" :disabled="busy" @click="emit('cancel')"
        >Abbrechen</UButton
      >
    </div>
  </form>
</template>
