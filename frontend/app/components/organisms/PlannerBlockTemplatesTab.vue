<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import { templateName, type CourseTemplate } from '~/lib/template-library'

defineProps<{
  templates: readonly CourseTemplate[]
  selectedTemplate: CourseTemplate | null
}>()

const query = defineModel<string>('query', { required: true })
const importedOnly = defineModel<boolean>('importedOnly', { required: true })
const selectedId = defineModel<string>('selectedId', { required: true })

const emit = defineEmits<{ insert: [] }>()
</script>

<template>
  <div class="grid gap-3">
    <div class="flex flex-wrap items-end justify-between gap-3">
      <SearchField
        v-model="query"
        label="Vorlagen durchsuchen"
        placeholder="Titel oder Lehrplan …"
        class="min-w-48 flex-1"
      />
      <USwitch v-model="importedOnly" label="Nur importierte Bausteine" />
    </div>
    <p v-if="!templates.length" class="text-muted">Keine passenden wiederverwendbaren Vorlagen gefunden.</p>
    <div v-else class="grid gap-3 sm:grid-cols-2">
      <div class="grid max-h-72 gap-2 overflow-y-auto pr-1">
        <UCard
          v-for="tpl in templates"
          :key="tpl.id"
          variant="subtle"
          class="cursor-pointer rounded-xl border transition-colors"
          :class="
            selectedId === tpl.id
              ? 'border-brand bg-elevated'
              : 'border-hairline bg-default hover:border-default'
          "
          :ui="{ body: 'grid gap-1.5 p-3' }"
          @click="selectedId = tpl.id"
        >
          <div class="flex items-start justify-between gap-2">
            <span class="wrap-anywhere font-medium text-default">{{ templateName(tpl) }}</span>
            <div class="flex shrink-0 flex-wrap gap-1">
              <UBadge v-if="tpl.building_block_id" color="info" variant="subtle" size="xs">Baustein</UBadge>
              <UBadge v-if="tpl.exam_required" color="warning" variant="subtle" size="xs">Prüfung</UBadge>
            </div>
          </div>
          <p v-if="tpl.description" class="line-clamp-2 text-xs text-muted">{{ tpl.description }}</p>
        </UCard>
      </div>
      <UCard
        variant="subtle"
        class="rounded-xl border border-hairline bg-elevated"
        :ui="{ body: 'grid gap-2 p-3.5 text-xs' }"
      >
        <template v-if="selectedTemplate">
          <p class="text-sm font-semibold text-default">{{ templateName(selectedTemplate) }}</p>
          <p v-if="selectedTemplate.description" class="text-default">{{ selectedTemplate.description }}</p>
          <p v-if="selectedTemplate.syllabus" class="text-muted">Lehrplan: {{ selectedTemplate.syllabus }}</p>
          <p v-if="selectedTemplate.prerequisites" class="text-muted">
            Voraussetzungen: {{ selectedTemplate.prerequisites }}
          </p>
          <div class="pt-2">
            <UButton
              type="button"
              color="primary"
              variant="solid"
              size="sm"
              icon="i-lucide-plus"
              class="rounded-full"
              @click="emit('insert')"
            >
              Vorlage übernehmen
            </UButton>
          </div>
        </template>
        <p v-else class="text-muted">Bitte links eine Vorlage auswählen, um Details zu prüfen.</p>
      </UCard>
    </div>
  </div>
</template>
