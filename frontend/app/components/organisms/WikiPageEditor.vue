<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import ForumDocument from '~/components/molecules/ForumDocument.vue'
import { useDirtyGuard } from '~/composables/useDirtyGuard'
import { acceptedFiles } from '~/lib/document-upload'
import { forumText, type ForumNode } from '~/lib/forum-document'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  hasEditableDraftRevision,
  wikiCategoryLabel,
  wikiDocumentToText,
  wikiTextToDocument,
  type WikiAttachment,
  type WikiCategory,
  type WikiCourseTemplate,
  type WikiCourseTemplateChoice,
  type WikiLocale,
  type WikiPageDetail,
  type WikiStatus,
} from '~/lib/wiki'

const props = defineProps<{
  mode: 'create' | 'edit'
  page?: WikiPageDetail
  categories: readonly WikiCategory[]
  attachments: readonly WikiAttachment[]
  templates: readonly WikiCourseTemplate[]
  templateChoices: readonly WikiCourseTemplateChoice[]
  canPublish: boolean
  appLocale: 'de' | 'en'
  busy?: boolean
  uploading?: boolean
}>()

const emit = defineEmits<{
  cancel: []
  save: [
    payload: {
      title: string
      locale: WikiLocale
      categoryId: string
      content: ForumNode
      status: WikiStatus
    },
  ]
  'upload-attachment': [file: File]
  'remove-attachment': [attachment: WikiAttachment]
  'link-template': [templateId: string]
  'unlink-template': [templateId: string]
}>()

const title = ref('')
const locale = ref<WikiLocale>('de')
const categoryId = ref('')
const bodyText = ref('')
const contentDirty = ref(false)
const activeTab = ref<'edit' | 'preview'>('edit')
const selectedTemplateId = ref('')
const localError = ref('')
const initialSnapshot = ref({
  title: '',
  locale: 'de' as WikiLocale,
  categoryId: '',
  bodyText: '',
})

const editorTabs = [
  { label: 'Bearbeiten', value: 'edit', icon: 'i-lucide-pencil' },
  { label: 'Vorschau', value: 'preview', icon: 'i-lucide-eye' },
]

const activeCategories = computed(() => props.categories.filter((cat) => !cat.archived))
const currentPageArchivedCategory = computed(() => {
  if (props.mode !== 'edit' || !props.page) return undefined
  if (activeCategories.value.some((cat) => cat.id === props.page?.category_id)) return undefined
  const existing = props.categories.find((cat) => cat.id === props.page?.category_id)
  const label = existing
    ? wikiCategoryLabel(existing, props.appLocale)
    : wikiCategoryLabel(props.page, props.appLocale) || 'Archivierte Kategorie'
  return { id: props.page.category_id, label: `${label} · Archiv` }
})
const selectedCategoryIsArchived = computed(
  () =>
    props.mode === 'edit' &&
    Boolean(categoryId.value) &&
    !activeCategories.value.some((cat) => cat.id === categoryId.value),
)

function hydrate() {
  localError.value = ''
  selectedTemplateId.value = ''
  activeTab.value = 'edit'
  if (props.mode === 'edit' && props.page) {
    title.value = props.page.title
    locale.value = props.page.locale
    categoryId.value = props.page.category_id
    bodyText.value = wikiDocumentToText(props.page.content)
    contentDirty.value = false
  } else {
    title.value = ''
    locale.value = props.appLocale
    categoryId.value = activeCategories.value[0]?.id ?? ''
    bodyText.value = ''
    contentDirty.value = false
  }
  initialSnapshot.value = {
    title: title.value,
    locale: locale.value,
    categoryId: categoryId.value,
    bodyText: bodyText.value,
  }
}

watch([() => props.mode, () => props.page?.id, () => props.page?.version], hydrate, { immediate: true })

const isDirty = computed(
  () =>
    title.value !== initialSnapshot.value.title ||
    locale.value !== initialSnapshot.value.locale ||
    categoryId.value !== initialSnapshot.value.categoryId ||
    bodyText.value !== initialSnapshot.value.bodyText,
)

useDirtyGuard(
  isDirty,
  'Es gibt ungespeicherte Änderungen an dieser Wikiseite. Möchtest du die Seite wirklich verlassen?',
)

const categoryItems = computed(() => {
  const items = activeCategories.value.map((cat) =>
    selectItem(wikiCategoryLabel(cat, props.appLocale), cat.id),
  )
  if (currentPageArchivedCategory.value) {
    items.unshift(selectItem(currentPageArchivedCategory.value.label, currentPageArchivedCategory.value.id))
  }
  return items
})
const localeItems = [selectItem('Deutsch (DE)', 'de'), selectItem('English (EN)', 'en')]

const availableTemplateItems = computed(() => {
  const linked = new Set(props.templates.map((tpl) => tpl.template_id))
  return props.templateChoices
    .filter((choice) => !linked.has(choice.id))
    .map((choice) => selectItem(choice.title, choice.id))
})

const canManageLinks = computed(() =>
  Boolean(props.mode === 'edit' && props.page && hasEditableDraftRevision(props.page)),
)

const previewDoc = computed<ForumNode | null>(() => {
  if (!contentDirty.value && props.mode === 'edit' && props.page) return props.page.content
  try {
    return wikiTextToDocument(bodyText.value, false)
  } catch {
    return null
  }
})

function onBodyUpdate(value: string) {
  bodyText.value = value
  contentDirty.value = true
  localError.value = ''
}

function onCancel() {
  if (
    isDirty.value &&
    typeof window !== 'undefined' &&
    typeof window.confirm === 'function' &&
    !window.confirm(
      'Es gibt ungespeicherte Änderungen an dieser Wikiseite. Möchtest du die Bearbeitung wirklich abbrechen?',
    )
  ) {
    return
  }
  emit('cancel')
}

function submit(targetStatus: WikiStatus) {
  localError.value = ''
  const trimmedTitle = title.value.trim()
  if (!trimmedTitle) {
    localError.value = 'Bitte gib einen Titel ein.'
    return
  }
  if (!categoryId.value) {
    localError.value = 'Bitte wähle eine Kategorie aus.'
    return
  }
  if (!activeCategories.value.some((cat) => cat.id === categoryId.value)) {
    localError.value = 'Die gewählte Kategorie ist archiviert. Bitte wähle eine aktive Kategorie aus.'
    return
  }
  let content: ForumNode
  try {
    content =
      !contentDirty.value && props.mode === 'edit' && props.page
        ? props.page.content
        : wikiTextToDocument(bodyText.value, targetStatus === 'published')
  } catch (reason) {
    localError.value =
      reason instanceof Error && reason.message === 'wiki_size'
        ? 'Der Inhalt überschreitet das Limit von 200 KB.'
        : 'Für die Veröffentlichung wird Inhalt benötigt.'
    return
  }
  if (targetStatus === 'published' && !forumText(content).trim()) {
    localError.value = 'Für die Veröffentlichung wird Inhalt benötigt.'
    return
  }
  emit('save', {
    title: trimmedTitle,
    locale: locale.value,
    categoryId: categoryId.value,
    content,
    status: targetStatus,
  })
}

function onLinkTemplate() {
  if (!selectedTemplateId.value) return
  emit('link-template', selectedTemplateId.value)
  selectedTemplateId.value = ''
}

function onTabChange(value: string | number) {
  if (value === 'edit' || value === 'preview') activeTab.value = value
}

function onLocaleChange(value: unknown) {
  const next = fromSelectValue(value)
  if (next === 'de' || next === 'en') locale.value = next
}
</script>

<template>
  <div class="min-w-0 space-y-4">
    <UCard :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']" :ui="{ body: 'space-y-4 p-5' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="font-display text-xl font-semibold">
          {{ mode === 'create' ? 'Neue Wikiseite' : 'Wikiseite bearbeiten' }}
        </h2>
        <UButton color="neutral" variant="ghost" size="sm" icon="i-lucide-x" @click="onCancel">
          Abbrechen
        </UButton>
      </div>

      <UAlert v-if="localError" color="error" variant="subtle" role="alert" :title="localError" />
      <UAlert
        v-if="!activeCategories.length"
        color="warning"
        variant="subtle"
        title="Keine aktive Wiki-Kategorie vorhanden. Bitte zuerst eine Kategorie anlegen."
      />
      <UAlert
        v-else-if="selectedCategoryIsArchived"
        color="warning"
        variant="subtle"
        title="Die aktuelle Kategorie dieser Seite ist archiviert. Bitte wähle vor dem Speichern eine aktive Kategorie aus."
      />

      <div class="grid gap-4 sm:grid-cols-2">
        <UFormField label="Titel" name="wiki-title" required class="sm:col-span-2">
          <UInput
            v-model="title"
            maxlength="200"
            placeholder="z. B. Leitfaden Kursabschluss"
            class="w-full"
          />
        </UFormField>
        <UFormField label="Kategorie" name="wiki-category" required>
          <USelect
            :model-value="toSelectValue(categoryId)"
            :items="categoryItems"
            value-key="value"
            label-key="label"
            class="w-full"
            @update:model-value="categoryId = fromSelectValue($event)"
          />
        </UFormField>
        <UFormField label="Sprache" name="wiki-locale" required>
          <USelect
            :model-value="toSelectValue(locale)"
            :items="localeItems"
            value-key="value"
            label-key="label"
            class="w-full"
            @update:model-value="onLocaleChange"
          />
        </UFormField>
      </div>

      <UTabs :model-value="activeTab" :items="editorTabs" size="sm" @update:model-value="onTabChange" />

      <UFormField
        v-if="activeTab === 'edit'"
        label="Inhalt"
        name="wiki-content"
        description="Formatierung: # Überschrift, > Zitat, - Liste, 1. Nummerierung, ``` Codeblock, --- Trennlinie."
      >
        <UTextarea
          :model-value="bodyText"
          :rows="12"
          autoresize
          maxlength="40000"
          placeholder="# Überblick&#10;Wichtige Hinweise für das Team …"
          class="w-full font-mono text-sm"
          @update:model-value="onBodyUpdate"
        />
      </UFormField>

      <div v-else class="min-h-48 rounded-xl border border-hairline bg-surface-muted/30 p-4 text-sm">
        <ForumDocument v-if="previewDoc?.content?.length" :node="previewDoc" />
        <p v-else class="text-muted">Noch kein Inhalt für die Vorschau vorhanden.</p>
      </div>

      <div class="flex flex-wrap items-center justify-end gap-2 border-t border-hairline/80 pt-3">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="onCancel"> Abbrechen </UButton>
        <UButton
          color="neutral"
          variant="soft"
          icon="i-lucide-save"
          :loading="busy"
          :disabled="busy || !activeCategories.length || selectedCategoryIsArchived"
          @click="submit('draft')"
        >
          Als Entwurf speichern
        </UButton>
        <UButton
          v-if="canPublish"
          color="primary"
          variant="solid"
          icon="i-lucide-send"
          :loading="busy"
          :disabled="busy || !activeCategories.length || selectedCategoryIsArchived"
          @click="submit('published')"
        >
          Veröffentlichen
        </UButton>
      </div>
    </UCard>

    <UCard
      v-if="mode === 'edit' && page"
      :class="[portalCardClass(), 'rounded-2xl']"
      :ui="{ body: 'space-y-4 p-5' }"
    >
      <h3 class="font-display text-base font-semibold">Anhänge & Kursvorlagen</h3>

      <UAlert
        v-if="page.status === 'archived'"
        color="neutral"
        variant="subtle"
        title="Archivierte Seiten können erst nach der Wiederherstellung verknüpft werden."
      />
      <UAlert
        v-else-if="!canManageLinks"
        color="info"
        variant="subtle"
        title="Anhänge und Kursvorlagen können nur auf einer Entwurfsrevision bearbeitet werden."
      >
        <template #actions>
          <UButton
            color="primary"
            variant="soft"
            size="xs"
            :disabled="busy || !activeCategories.length || selectedCategoryIsArchived"
            @click="submit('draft')"
          >
            Entwurf anlegen
          </UButton>
        </template>
      </UAlert>

      <template v-else>
        <div class="space-y-2">
          <p class="text-sm font-medium">Anhänge ({{ attachments.length }})</p>
          <ul v-if="attachments.length" class="space-y-2">
            <li
              v-for="item in attachments"
              :key="item.id"
              class="flex items-center justify-between gap-2 rounded-xl border border-hairline/80 px-3 py-2"
            >
              <span class="min-w-0 flex-1 truncate text-sm">{{ item.name }}</span>
              <UButton
                color="error"
                variant="ghost"
                size="xs"
                icon="i-lucide-x"
                :disabled="busy || uploading"
                @click="emit('remove-attachment', item)"
              >
                Entfernen
              </UButton>
            </li>
          </ul>
          <PortalFilePicker
            label="Datei hochladen und anhängen"
            :accept="acceptedFiles"
            :disabled="busy || uploading"
            @select="emit('upload-attachment', $event)"
          />
          <p v-if="uploading" role="status" class="text-xs text-muted">
            Datei wird hochgeladen und geprüft …
          </p>
        </div>

        <USeparator />

        <div class="space-y-2">
          <p class="text-sm font-medium">Verknüpfte Kursvorlagen ({{ templates.length }})</p>
          <ul v-if="templates.length" class="flex flex-wrap gap-2">
            <li v-for="tpl in templates" :key="tpl.template_id" class="inline-flex">
              <UBadge
                color="neutral"
                variant="outline"
                size="md"
                class="gap-1 rounded-full py-0.5 pr-1 pl-2.5"
              >
                <span>{{ tpl.title }}</span>
                <UButton
                  color="neutral"
                  variant="ghost"
                  size="xs"
                  icon="i-lucide-x"
                  aria-label="Verknüpfung entfernen"
                  class="rounded-full"
                  :disabled="busy"
                  @click="emit('unlink-template', tpl.template_id)"
                />
              </UBadge>
            </li>
          </ul>
          <div class="flex flex-wrap items-center gap-2">
            <USelect
              :model-value="toSelectValue(selectedTemplateId)"
              :items="availableTemplateItems"
              value-key="value"
              label-key="label"
              aria-label="Kursvorlage zum Verknüpfen auswählen"
              placeholder="Kursvorlage auswählen …"
              class="min-w-56 flex-1"
              :disabled="!availableTemplateItems.length || busy"
              @update:model-value="selectedTemplateId = fromSelectValue($event)"
            />
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-link"
              :disabled="!selectedTemplateId || busy"
              @click="onLinkTemplate"
            >
              Verknüpfen
            </UButton>
          </div>
          <p v-if="!availableTemplateItems.length" class="text-xs text-muted">
            Keine weiteren verfügbaren Kursvorlagen zum Verknüpfen.
          </p>
        </div>
      </template>
    </UCard>
  </div>
</template>
