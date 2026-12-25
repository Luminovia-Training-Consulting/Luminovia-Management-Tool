<script setup lang="ts">
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import type { TaxonomyTopic, topicDraft } from '~/lib/topics'

type TopicDraft = ReturnType<typeof topicDraft>

defineProps<{
  open: boolean
  archive: boolean
  selected: TaxonomyTopic | undefined
  draft: TopicDraft
  kindItems: readonly PortalSelectItem[]
  parentItems: readonly PortalSelectItem[]
  warning: string
  busy: boolean
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  'update:draft': [value: TopicDraft]
  submit: []
}>()
</script>

<template>
  <UModal
    :open="open"
    :dismissible="!busy"
    :close="!busy"
    :title="archive ? 'Archivstatus ändern' : selected ? 'Eintrag bearbeiten' : 'Neuer Eintrag'"
    :description="
      archive
        ? 'Archivstatus des ausgewählten Katalogeintrags aktualisieren.'
        : selected
          ? 'Bezeichnungen, Art und Zuordnung des Katalogeintrags bearbeiten.'
          : 'Neuen Eintrag im Themenkatalog anlegen.'
    "
    :ui="{ content: 'max-h-[92dvh] w-[min(44rem,calc(100%-2rem))] max-w-none' }"
    @update:open="emit('update:open', $event)"
  >
    <template #body>
      <form id="topic-catalogue-form" class="grid gap-3 text-sm" @submit.prevent="emit('submit')">
        <p v-if="archive">
          {{ selected?.label_de }} {{ selected?.archived_at ? 'wiederherstellen' : 'archivieren' }}?
          Bestehende Verknüpfungen bleiben erhalten.
        </p>
        <template v-else>
          <UFormField label="Name (Deutsch)" name="label_de" required>
            <UInput
              :model-value="draft.label_de"
              required
              maxlength="120"
              class="w-full"
              @update:model-value="emit('update:draft', { ...draft, label_de: String($event ?? '') })"
            />
          </UFormField>
          <UFormField label="Name (Englisch)" name="label_en" required>
            <UInput
              :model-value="draft.label_en"
              required
              maxlength="120"
              class="w-full"
              @update:model-value="emit('update:draft', { ...draft, label_en: String($event ?? '') })"
            />
          </UFormField>
          <UFormField label="Art" name="kind">
            <USelect
              :model-value="draft.kind"
              :items="[...kindItems]"
              value-key="value"
              label-key="label"
              class="w-full"
              @update:model-value="
                emit('update:draft', {
                  ...draft,
                  kind: String($event ?? 'topic') as TaxonomyTopic['kind'],
                })
              "
            />
          </UFormField>
          <UFormField label="Übergeordnet" name="parent_id">
            <USelect
              :model-value="toSelectValue(draft.parent_id)"
              :items="[...parentItems]"
              value-key="value"
              label-key="label"
              class="w-full"
              @update:model-value="emit('update:draft', { ...draft, parent_id: fromSelectValue($event) })"
            />
          </UFormField>
          <UFormField label="Aliasse, mit Komma getrennt" name="aliases">
            <UInput
              :model-value="draft.aliases"
              maxlength="2500"
              class="w-full"
              @update:model-value="emit('update:draft', { ...draft, aliases: String($event ?? '') })"
            />
          </UFormField>
          <UFormField label="Beschreibung (Deutsch)" name="description_de">
            <UTextarea
              :model-value="draft.description_de"
              maxlength="4000"
              class="w-full"
              @update:model-value="emit('update:draft', { ...draft, description_de: String($event ?? '') })"
            />
          </UFormField>
          <UFormField label="Beschreibung (Englisch)" name="description_en">
            <UTextarea
              :model-value="draft.description_en"
              maxlength="4000"
              class="w-full"
              @update:model-value="emit('update:draft', { ...draft, description_en: String($event ?? '') })"
            />
          </UFormField>
        </template>
        <UAlert v-if="warning" color="error" variant="subtle" role="alert" :title="warning" />
      </form>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('update:open', false)"
          >Abbrechen</UButton
        >
        <UButton
          type="submit"
          form="topic-catalogue-form"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          >{{ archive ? 'Änderung bestätigen' : 'Speichern' }}</UButton
        >
      </div>
    </template>
  </UModal>
</template>
