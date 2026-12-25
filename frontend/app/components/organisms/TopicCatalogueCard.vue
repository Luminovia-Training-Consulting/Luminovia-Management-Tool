<script setup lang="ts">
import { portalCardClass } from '~/lib/tones'
import { topicLabels, type TaxonomyTopic } from '~/lib/topics'

defineProps<{
  item: TaxonomyTopic
  parentLabelText: string
  manage: boolean
  canAssign: boolean
  canDelete: boolean
  busy: boolean
  selected: boolean
  copied: boolean
}>()

const emit = defineEmits<{
  shiftPointerdown: [shiftKey: boolean]
  toggleSelect: [checked: boolean]
  edit: []
  duplicate: []
  toggleArchive: []
  assign: []
  delete: []
  copyId: []
}>()
</script>

<template>
  <UCard
    :class="['list-row-virtual wrap-anywhere', portalCardClass({ accent: 'peach' })]"
    :ui="{ body: 'grid gap-2 p-4 text-sm' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <span v-if="manage" class="shrink-0" @pointerdown="emit('shiftPointerdown', $event.shiftKey)">
          <UCheckbox
            :model-value="selected"
            :disabled="busy"
            :aria-label="item.label_de + ' auswählen'"
            @update:model-value="emit('toggleSelect', $event === true)"
          />
        </span>
        <h3 class="font-display text-base font-semibold">{{ item.label_de }} · {{ item.label_en }}</h3>
      </div>
      <div class="flex flex-wrap items-center gap-1.5">
        <UBadge v-if="item.parent_id" color="neutral" variant="outline">
          Übergeordnet: {{ parentLabelText }}
        </UBadge>
        <UBadge
          color="neutral"
          :variant="item.archived_at ? 'subtle' : 'soft'"
          :class="item.archived_at ? '' : 'bg-tone/15 text-tone ring-1 ring-inset ring-tone/30'"
          >{{ topicLabels[item.kind] }} {{ item.archived_at ? '· Archiv' : '' }}</UBadge
        >
      </div>
    </div>
    <p v-if="item.aliases.length" class="text-muted">{{ item.aliases.join(' · ') }}</p>
    <p v-if="item.description_de || item.description_en">
      {{ item.description_de || item.description_en }}
    </p>
    <div v-if="item.related_courses.length" class="flex flex-wrap gap-1.5">
      <UButton
        v-for="course in item.related_courses"
        :key="course.id"
        :to="{ path: '/courses', query: { template: course.id } }"
        color="neutral"
        variant="soft"
        size="sm"
        class="min-h-0 h-7 rounded-full px-2.5 text-xs"
      >
        {{ course.title }}
      </UButton>
    </div>
    <div class="flex flex-wrap gap-2">
      <template v-if="manage">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('edit')"
          >Bearbeiten</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-copy"
          class="rounded-full"
          :disabled="busy"
          @click="emit('duplicate')"
        >
          Duplizieren
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('toggleArchive')"
          >{{ item.archived_at ? 'Wiederherstellen' : 'Archivieren' }}</UButton
        >
        <UButton
          v-if="canAssign && !item.archived_at"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('assign')"
          >Dozent:in zuordnen</UButton
        >
        <UButton
          v-if="canDelete"
          type="button"
          color="error"
          variant="solid"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('delete')"
          >Endgültig löschen</UButton
        >
      </template>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
        class="rounded-full"
        @click="emit('copyId')"
      >
        {{ copied ? 'ID kopiert' : 'ID kopieren' }}
      </UButton>
    </div>
  </UCard>
</template>
