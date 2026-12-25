<script setup lang="ts">
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import type { ProfileTopic } from '~/lib/profile'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  hasTemplate: boolean
  hasJobs: boolean
  hasMatching: boolean
  title: string
  description: string
  syllabus: string
  prerequisites: string
  examRequired: boolean
  topics: readonly ProfileTopic[]
  topicIds: readonly string[]
  topicPickerItems: readonly { id: string; title: string }[]
  matchingLanguages: string
  matchingTopics: readonly string[]
  matchingTopicPickerItems: readonly { id: string; title: string }[]
  matchingEvidence: boolean
  canEditMatching: boolean
  isMatchingOverride: boolean
  saving: boolean
}>()

const emit = defineEmits<{
  'update:title': [value: string]
  'update:description': [value: string]
  'update:syllabus': [value: string]
  'update:prerequisites': [value: string]
  'update:examRequired': [value: boolean]
  addTopic: [id: string]
  removeTopic: [id: string]
  saveTemplate: []
  'update:matchingLanguages': [value: string]
  'update:matchingEvidence': [value: boolean]
  addMatchingTopic: [id: string]
  removeMatchingTopic: [id: string]
  saveMatching: []
}>()

function topicTitle(id: string): string {
  const found = props.topics.find((topic) => topic.id === id)
  return found ? found.label_de || found.label_en : id.slice(0, 8)
}
</script>

<template>
  <div class="grid gap-4">
    <UAlert
      v-if="!props.hasTemplate"
      color="info"
      variant="subtle"
      description="Dieser Kurs ist keiner Vorlage zugeordnet. Titel und Beschreibung können nur mit Vorlage geändert werden."
    />
    <template v-else>
      <UFormField label="Kurstitel">
        <UInput
          :model-value="props.title"
          :maxlength="200"
          :disabled="props.saving"
          class="w-full"
          @update:model-value="emit('update:title', String($event ?? ''))"
        />
      </UFormField>
      <UFormField label="Beschreibung">
        <UTextarea
          :model-value="props.description"
          :rows="4"
          :maxlength="12000"
          :disabled="props.saving"
          class="w-full"
          @update:model-value="emit('update:description', String($event ?? ''))"
        />
      </UFormField>
      <UFormField label="Kursinhalte / Syllabus">
        <UTextarea
          :model-value="props.syllabus"
          :rows="4"
          :maxlength="30000"
          :disabled="props.saving"
          class="w-full"
          @update:model-value="emit('update:syllabus', String($event ?? ''))"
        />
      </UFormField>
      <UFormField label="Voraussetzungen">
        <UTextarea
          :model-value="props.prerequisites"
          :rows="3"
          :maxlength="8000"
          :disabled="props.saving"
          class="w-full"
          @update:model-value="emit('update:prerequisites', String($event ?? ''))"
        />
      </UFormField>
      <div class="flex flex-wrap items-center gap-4">
        <UCheckbox
          :model-value="props.examRequired"
          label="Prüfung erforderlich"
          :disabled="props.saving"
          @update:model-value="emit('update:examRequired', $event === true)"
        />
      </div>
      <div
        v-if="props.topics.length || props.topicIds.length"
        class="grid gap-2 rounded-xl border border-default/80 p-3"
      >
        <p class="text-xs font-semibold text-muted">Vorlagenthemen</p>
        <div v-if="props.topicIds.length" class="flex flex-wrap gap-1.5">
          <UBadge
            v-for="id in props.topicIds"
            :key="id"
            color="neutral"
            variant="subtle"
            class="gap-1 rounded-full pr-1"
          >
            <span class="wrap-anywhere">{{ topicTitle(id) }}</span>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="xs"
              square
              icon="i-lucide-x"
              :ui="{ leadingIcon: 'size-3' }"
              class="size-11 min-h-11 shrink-0 rounded-full p-0 text-muted hover:text-default lg:size-5 lg:min-h-0"
              :disabled="props.saving"
              :aria-label="'Thema entfernen: ' + topicTitle(id)"
              @click="emit('removeTopic', id)"
            />
          </UBadge>
        </div>
        <ProfileTopicPicker
          v-if="props.topicPickerItems.length"
          :topics="props.topicPickerItems"
          :busy="props.saving"
          label="Thema hinzufügen"
          placeholder="Thema suchen und hinzufügen"
          @select="emit('addTopic', $event)"
        />
      </div>
      <div class="flex justify-end">
        <UButton
          type="button"
          :disabled="props.saving || !props.title.trim()"
          :label="props.saving ? 'Wird gespeichert …' : 'Titel, Inhalte & Themen speichern'"
          @click="emit('saveTemplate')"
        />
      </div>
    </template>

    <UCard
      v-if="props.hasJobs && props.hasMatching"
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'grid gap-3 p-4 sm:p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-sm font-bold tracking-tight">Qualifikationsanforderungen (Auftrag)</h3>
        <UBadge
          v-if="props.isMatchingOverride"
          color="warning"
          variant="subtle"
          label="Admin-Override aktiv"
        />
      </div>
      <UFormField label="Unterrichtssprachen (ISO-Codes, kommagetrennt, z. B. de, en)">
        <UInput
          :model-value="props.matchingLanguages"
          :disabled="props.saving || !props.canEditMatching"
          class="w-full"
          @update:model-value="emit('update:matchingLanguages', String($event ?? ''))"
        />
      </UFormField>
      <UCheckbox
        :model-value="props.matchingEvidence"
        label="Dokumentennachweis erforderlich"
        :disabled="props.saving || !props.canEditMatching"
        @update:model-value="emit('update:matchingEvidence', $event === true)"
      />
      <div v-if="props.topics.length || props.matchingTopics.length" class="grid gap-2">
        <p class="text-xs font-semibold text-muted">Qualifikationsthemen</p>
        <div v-if="props.matchingTopics.length" class="flex flex-wrap gap-1.5">
          <UBadge
            v-for="id in props.matchingTopics"
            :key="'match-' + id"
            color="neutral"
            variant="subtle"
            class="gap-1 rounded-full pr-1"
          >
            <span class="wrap-anywhere">{{ topicTitle(id) }}</span>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="xs"
              square
              icon="i-lucide-x"
              :ui="{ leadingIcon: 'size-3' }"
              class="size-11 min-h-11 shrink-0 rounded-full p-0 text-muted hover:text-default lg:size-5 lg:min-h-0"
              :disabled="props.saving || !props.canEditMatching"
              :aria-label="'Qualifikationsthema entfernen: ' + topicTitle(id)"
              @click="emit('removeMatchingTopic', id)"
            />
          </UBadge>
        </div>
        <ProfileTopicPicker
          v-if="props.matchingTopicPickerItems.length"
          :topics="props.matchingTopicPickerItems"
          :busy="props.saving || !props.canEditMatching"
          label="Qualifikationsthema hinzufügen"
          placeholder="Qualifikationsthema suchen und hinzufügen"
          @select="emit('addMatchingTopic', $event)"
        />
      </div>
      <UAlert
        v-if="!props.canEditMatching"
        color="info"
        variant="subtle"
        description="Die Anforderungen dieses Auftrags sind im aktuellen Status gesperrt."
      />
      <div v-else class="flex justify-end">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :disabled="props.saving"
          label="Qualifikationen speichern"
          @click="emit('saveMatching')"
        />
      </div>
    </UCard>
  </div>
</template>
