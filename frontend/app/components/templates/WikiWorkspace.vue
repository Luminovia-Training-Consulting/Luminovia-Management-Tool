<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import WikiPageList from '~/components/organisms/WikiPageList.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useWikiWorkspace } from '~/composables/useWikiWorkspace'
import { forumCategorySchema } from '~/lib/forum'
import { scopedRpc } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { invalidateWikiCache, wikiCategoryLabel } from '~/lib/wiki'

const WikiPageView = defineAsyncComponent(() => import('~/components/organisms/WikiPageView.vue'))
const WikiPageEditor = defineAsyncComponent(() => import('~/components/organisms/WikiPageEditor.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const wiki = useWikiWorkspace()
const client = usePortal()
const { session, permissions } = usePortalAuth()

const categoryModalOpen = ref(false)
const categoryId = ref('')
const blankCategory = () => ({ slug: '', label_de: '', label_en: '', archived: false })
const categoryForm = ref(blankCategory())
const categoryBusy = ref(false)
const categoryFeedback = shallowRef<{ tone: 'success' | 'error'; text: string } | null>(null)
let categoryController: AbortController | undefined
onScopeDispose(() => categoryController?.abort())

const categoryItems = computed(() => [
  selectItem('Neue Kategorie', ''),
  ...wiki.categories.value.map((row) =>
    selectItem(`${wikiCategoryLabel(row, wiki.appLocale.value)}${row.archived ? ' · Archiv' : ''}`, row.id),
  ),
])
const categoryValid = computed(() => forumCategorySchema.safeParse(categoryForm.value).success)

watch(categoryId, (id) => {
  const existing = wiki.categories.value.find((item) => item.id === id)
  categoryForm.value = existing
    ? {
        slug: existing.slug,
        label_de: existing.label_de,
        label_en: existing.label_en,
        archived: existing.archived,
      }
    : blankCategory()
  categoryFeedback.value = null
})

function openCategoryModal() {
  if (!wiki.canPublish.value) return
  categoryId.value = ''
  categoryForm.value = blankCategory()
  categoryFeedback.value = null
  categoryModalOpen.value = true
}

async function saveCategory() {
  const actor = session.value
  if (!client || !actor || !wiki.canPublish.value || categoryBusy.value) return
  const parsed = forumCategorySchema.safeParse(categoryForm.value)
  if (!parsed.success) {
    categoryFeedback.value = { tone: 'error', text: 'Bitte Kürzel und beide Bezeichnungen prüfen.' }
    return
  }
  categoryController?.abort()
  const ctrl = new AbortController()
  categoryController = ctrl
  categoryBusy.value = true
  categoryFeedback.value = null
  try {
    await scopedRpc(
      { client, session: actor, permissions: permissions.value, signal: ctrl.signal },
      'save_knowledge_category',
      {
        p_id: categoryId.value || null,
        p_kind: 'wiki',
        p_slug: parsed.data.slug,
        p_label_de: parsed.data.label_de,
        p_label_en: parsed.data.label_en,
        p_archived: parsed.data.archived,
      },
    )
    if (ctrl.signal.aborted) return
    invalidateWikiCache(actor.user.id)
    categoryFeedback.value = {
      tone: 'success',
      text: categoryId.value ? 'Kategorie aktualisiert.' : 'Kategorie angelegt.',
    }
    if (!categoryId.value) categoryForm.value = blankCategory()
    wiki.retry()
  } catch {
    if (!ctrl.signal.aborted)
      categoryFeedback.value = { tone: 'error', text: 'Kategorie konnte nicht gespeichert werden.' }
  } finally {
    if (categoryController === ctrl) categoryController = undefined
    if (!ctrl.signal.aborted) categoryBusy.value = false
  }
}
</script>

<template>
  <section class="mx-auto max-w-6xl space-y-4 wrap-anywhere">
    <PageHeader
      :level="1"
      accent="blue"
      title="Wiki"
      description="Interne Wissensdatenbank mit Revisionen, Anhängen und verknüpften Kursvorlagen."
    >
      <template #actions>
        <UButton
          v-if="wiki.selectedId.value && !wiki.editorOpen.value"
          color="neutral"
          variant="outline"
          icon="i-lucide-list"
          class="rounded-full lg:hidden"
          @click="wiki.clearSelection"
        >
          Alle Seiten
        </UButton>
        <UButton
          v-if="wiki.canPublish.value"
          color="neutral"
          variant="outline"
          icon="i-lucide-tags"
          class="rounded-full"
          @click="openCategoryModal"
        >
          Kategorien
        </UButton>
        <UButton
          v-if="wiki.access.value?.can_author && !wiki.editorOpen.value"
          color="primary"
          variant="solid"
          icon="i-lucide-file-plus-2"
          class="rounded-full"
          @click="wiki.openCreateEditor"
        >
          Neue Seite
        </UButton>
      </template>
    </PageHeader>

    <AsyncState
      v-if="wiki.redirecting.value || wiki.state.value === 'loading'"
      state="loading"
      variant="cards"
    />
    <AsyncState
      v-else-if="
        wiki.state.value === 'denied' || (wiki.state.value === 'unavailable' && !wiki.pages.value.length)
      "
      :state="wiki.state.value"
      @retry="wiki.retry"
    />

    <template v-else>
      <UAlert
        v-if="wiki.actionSuccess.value"
        color="success"
        variant="subtle"
        role="status"
        :title="wiki.actionSuccess.value"
      />
      <UAlert
        v-if="wiki.actionError.value || wiki.state.value === 'unavailable'"
        color="error"
        variant="subtle"
        role="alert"
        :title="
          wiki.actionError.value || 'Aktualisierung fehlgeschlagen. Angezeigter Stand kann veraltet sein.'
        "
      >
        <template v-if="wiki.state.value === 'unavailable'" #actions>
          <UButton
            type="button"
            color="error"
            variant="soft"
            size="xs"
            class="rounded-full"
            @click="wiki.retry"
          >
            Erneut versuchen
          </UButton>
        </template>
      </UAlert>

      <div class="grid items-start gap-4 lg:grid-cols-[minmax(18rem,22rem)_minmax(0,1fr)]">
        <WikiPageList
          v-model:search="wiki.search.value"
          v-model:category-filter="wiki.categoryFilter.value"
          v-model:locale-filter="wiki.localeFilter.value"
          v-model:status-filter="wiki.statusFilter.value"
          :pages="wiki.filteredPages.value"
          :categories="wiki.categories.value"
          :selected-id="wiki.selectedId.value"
          :can-publish="wiki.canPublish.value"
          :include-archived="wiki.includeArchived.value"
          :app-locale="wiki.appLocale.value"
          :busy="wiki.busy.value"
          @filter="wiki.applyFilters"
          @select="wiki.selectPage"
          @create="wiki.openCreateEditor"
          @toggle-archived="wiki.toggleArchived"
        />

        <div class="min-w-0 space-y-4">
          <WikiPageEditor
            v-if="wiki.editorOpen.value"
            :mode="wiki.editorMode.value"
            :page="wiki.editorMode.value === 'edit' ? wiki.selectedPage.value : undefined"
            :categories="wiki.activeCategories.value"
            :attachments="wiki.attachments.value"
            :templates="wiki.templates.value"
            :template-choices="wiki.templateChoices.value"
            :can-publish="wiki.canPublish.value"
            :app-locale="wiki.appLocale.value"
            :busy="wiki.busy.value"
            :uploading="wiki.uploading.value"
            @cancel="wiki.closeEditor"
            @save="wiki.saveEditor"
            @upload-attachment="wiki.uploadAttachment"
            @remove-attachment="wiki.removeAttachment"
            @link-template="wiki.linkTemplate"
            @unlink-template="wiki.unlinkTemplate"
          />

          <AsyncState v-else-if="wiki.detailLoading.value" state="loading" variant="detail" />

          <UAlert
            v-else-if="wiki.detailError.value"
            color="error"
            variant="subtle"
            role="alert"
            :title="wiki.detailError.value"
          />

          <template v-else-if="wiki.selectedPage.value">
            <WikiPageView
              v-model:history-open="wiki.historyOpen.value"
              :page="wiki.selectedPage.value"
              :attachments="wiki.attachments.value"
              :templates="wiki.templates.value"
              :history="wiki.history.value"
              :history-loading="wiki.historyLoading.value"
              :history-error="wiki.historyError.value"
              :can-edit="wiki.canEditSelected.value"
              :can-publish="wiki.canPublish.value"
              :can-delete="wiki.canDeletePages.value"
              :app-locale="wiki.appLocale.value"
              :busy="wiki.busy.value"
              @edit="wiki.openEditEditor"
              @publish="wiki.publishSelected"
              @archive="wiki.archiveSelected"
              @restore="wiki.restoreSelected"
              @open-history="wiki.openHistory"
              @download="wiki.downloadAttachment"
              @delete="wiki.requestDeletePage"
              @back="wiki.clearSelection"
            />
            <UCard
              v-if="wiki.templates.value.length"
              :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']"
              :ui="{ body: 'flex flex-wrap items-center gap-2 p-4' }"
            >
              <span class="mr-1 text-sm font-semibold">Kursvorlagen öffnen:</span>
              <UButton
                v-for="tpl in wiki.templates.value"
                :key="tpl.template_id"
                :to="`/templates?template=${encodeURIComponent(tpl.template_id)}`"
                :color="tpl.archived ? 'neutral' : 'info'"
                variant="soft"
                size="sm"
                icon="i-lucide-book-open"
                class="rounded-full"
                >{{ tpl.title }}{{ tpl.archived ? ' (Archiv)' : '' }}</UButton
              >
            </UCard>
          </template>
          <UCard v-else :class="[portalCardClass(), 'rounded-2xl']" :ui="{ body: 'p-8 text-center' }">
            <div class="mx-auto flex max-w-md flex-col items-center gap-3">
              <UIcon name="i-lucide-book-open-text" class="size-8 text-muted" aria-hidden="true" />
              <p class="font-display text-lg font-semibold">Wikiseite auswählen</p>
              <p class="text-sm text-muted">
                Wähle links einen Eintrag aus oder erstelle eine neue Seite für die Wissensdatenbank.
              </p>
              <UButton
                v-if="wiki.access.value?.can_author"
                color="primary"
                variant="soft"
                icon="i-lucide-file-plus-2"
                @click="wiki.openCreateEditor"
              >
                Neue Seite erstellen
              </UButton>
            </div>
          </UCard>
        </div>
      </div>
      <UModal
        v-model:open="categoryModalOpen"
        :dismissible="!categoryBusy"
        :close="!categoryBusy"
        title="Wiki-Kategorien verwalten"
        description="Kategorien für Wiki-Seiten anlegen, bearbeiten oder archivieren."
        :ui="{ content: 'w-[min(32rem,calc(100%-2rem))] max-w-none' }"
      >
        <template #body>
          <form class="grid gap-3 text-sm" @submit.prevent="saveCategory">
            <UAlert
              v-if="categoryFeedback"
              :color="categoryFeedback.tone"
              variant="subtle"
              :role="categoryFeedback.tone === 'error' ? 'alert' : 'status'"
              :description="categoryFeedback.text"
            />
            <label class="grid gap-1 font-medium">
              Kategorie
              <USelect
                :model-value="toSelectValue(categoryId)"
                :items="categoryItems"
                value-key="value"
                label-key="label"
                :disabled="categoryBusy"
                class="w-full"
                @update:model-value="categoryId = fromSelectValue($event)"
              />
            </label>
            <label class="grid gap-1 font-medium">
              Kürzel
              <UInput
                v-model="categoryForm.slug"
                required
                :maxlength="80"
                placeholder="z. B. lehrmaterial"
                :disabled="categoryBusy"
                class="w-full"
              />
            </label>
            <label class="grid gap-1 font-medium">
              Bezeichnung auf Deutsch
              <UInput
                v-model="categoryForm.label_de"
                required
                :maxlength="120"
                :disabled="categoryBusy"
                class="w-full"
              />
            </label>
            <label class="grid gap-1 font-medium">
              Bezeichnung auf Englisch
              <UInput
                v-model="categoryForm.label_en"
                required
                :maxlength="120"
                :disabled="categoryBusy"
                class="w-full"
              />
            </label>
            <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                :aria-pressed="categoryForm.archived"
                :disabled="categoryBusy"
                class="rounded-full"
                @click="categoryForm.archived = !categoryForm.archived"
              >
                {{ categoryForm.archived ? 'Archiviert' : 'Aktiv' }}
              </UButton>
              <div class="flex flex-wrap gap-2">
                <UButton
                  type="button"
                  color="neutral"
                  variant="ghost"
                  :disabled="categoryBusy"
                  class="rounded-full"
                  @click="categoryModalOpen = false"
                >
                  Schließen
                </UButton>
                <UButton
                  type="submit"
                  color="primary"
                  variant="solid"
                  :disabled="categoryBusy || !categoryValid"
                  :loading="categoryBusy"
                  class="rounded-full"
                >
                  Kategorie speichern
                </UButton>
              </div>
            </div>
          </form>
        </template>
      </UModal>

      <PermanentDeletionDialog
        v-if="wiki.deleteDialogOpen.value && wiki.selectedPage.value && wiki.deleteCtx.value"
        :open="wiki.deleteDialogOpen.value"
        :ctx="wiki.deleteCtx.value"
        kind="wiki_page"
        :target-id="wiki.selectedPage.value.id"
        :target-label="wiki.selectedPage.value.title"
        @update:open="wiki.deleteDialogOpen.value = $event"
        @deleted="wiki.onPageDeleted"
      />
    </template>
  </section>
</template>
