<script setup lang="ts">
import { onScopeDispose, ref } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ForumDocument from '~/components/molecules/ForumDocument.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'
import {
  wikiCategoryLabel,
  wikiStatusMeta,
  type WikiAttachment,
  type WikiCourseTemplate,
  type WikiPageDetail,
  type WikiRevision,
} from '~/lib/wiki'

const props = defineProps<{
  page: WikiPageDetail
  attachments: readonly WikiAttachment[]
  templates: readonly WikiCourseTemplate[]
  history: readonly WikiRevision[]
  historyLoading: boolean
  historyError: string
  canEdit: boolean
  canPublish: boolean
  canDelete: boolean
  appLocale: 'de' | 'en'
  busy?: boolean
}>()

const historyOpen = defineModel<boolean>('historyOpen', { required: true })

const emit = defineEmits<{
  edit: []
  publish: []
  archive: []
  restore: []
  'open-history': []
  download: [attachment: WikiAttachment]
  delete: []
  back: []
}>()

const copiedLink = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copyTimer))

async function copyPageLink() {
  if (typeof window === 'undefined' || !navigator.clipboard?.writeText) return
  try {
    const url = new URL('/wiki?page=' + encodeURIComponent(props.page.id), window.location.origin).toString()
    await navigator.clipboard.writeText(url)
    copiedLink.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copiedLink.value = false
    }, 2000)
  } catch {
    /* Clipboard access may be blocked in restricted browser contexts. */
  }
}
</script>

<template>
  <div class="min-w-0 space-y-4">
    <UCard :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']" :ui="{ body: 'space-y-4 p-5' }">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="min-w-0 flex-1 space-y-2">
          <div class="flex flex-wrap items-center gap-1.5">
            <UBadge
              :color="wikiStatusMeta(page.status).color"
              variant="subtle"
              :icon="wikiStatusMeta(page.status).icon"
            >
              {{ wikiStatusMeta(page.status).label }}
            </UBadge>
            <UBadge v-if="page.has_draft && page.status === 'published'" color="warning" variant="outline">
              Entwurf v{{ page.version }} offen
            </UBadge>
            <UBadge color="neutral" variant="soft">
              {{ wikiCategoryLabel(page, appLocale) || 'Ohne Kategorie' }}
            </UBadge>
            <UBadge color="neutral" variant="outline" class="uppercase">
              {{ page.locale }}
            </UBadge>
          </div>
          <h2 class="font-display text-2xl font-semibold tracking-tight wrap-anywhere">
            {{ page.title }}
          </h2>
          <p class="text-xs text-muted-foreground tabular-nums">
            Version {{ page.version }}
            <template v-if="page.published_version !== null">
              · Veröffentlicht: v{{ page.published_version }}
            </template>
            <template v-if="page.owner_name"> · {{ page.owner_name }} </template>
            · Aktualisiert {{ formatDateTimeDe(page.updated_at) }}
          </p>
        </div>
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          icon="i-lucide-arrow-left"
          class="lg:hidden"
          @click="emit('back')"
        >
          Übersicht
        </UButton>
      </div>

      <div class="flex flex-wrap items-center gap-2 border-t border-hairline/80 pt-3">
        <UButton
          v-if="canEdit"
          color="primary"
          variant="solid"
          size="sm"
          icon="i-lucide-pencil"
          :disabled="busy"
          @click="emit('edit')"
        >
          Bearbeiten
        </UButton>
        <UButton
          v-if="canPublish && page.status !== 'archived' && (page.status === 'draft' || page.has_draft)"
          color="success"
          variant="soft"
          size="sm"
          icon="i-lucide-send"
          :disabled="busy"
          @click="emit('publish')"
        >
          Veröffentlichen
        </UButton>
        <UButton
          v-if="canPublish && page.status !== 'archived'"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-archive"
          :disabled="busy"
          @click="emit('archive')"
        >
          Archivieren
        </UButton>
        <UButton
          v-if="canPublish && page.status === 'archived'"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-archive-restore"
          :disabled="busy"
          @click="emit('restore')"
        >
          Wiederherstellen
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-history"
          @click="emit('open-history')"
        >
          Historie
        </UButton>
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          :icon="copiedLink ? 'i-lucide-check' : 'i-lucide-link-2'"
          @click="copyPageLink"
        >
          {{ copiedLink ? 'Link kopiert' : 'Link kopieren' }}
        </UButton>
        <UButton
          v-if="canDelete"
          color="error"
          variant="ghost"
          size="sm"
          icon="i-lucide-trash-2"
          :disabled="busy"
          @click="emit('delete')"
        >
          Löschen
        </UButton>
      </div>
    </UCard>

    <UCard :class="[portalCardClass(), 'rounded-2xl']" :ui="{ body: 'p-5 sm:p-6' }">
      <ForumDocument v-if="page.content.content?.length" :node="page.content" />
      <AsyncState v-else state="empty" message="Diese Wikiseite enthält noch keinen Text." />
    </UCard>

    <div class="grid gap-4 md:grid-cols-2">
      <UCard :class="[portalCardClass(), 'rounded-2xl']" :ui="{ body: 'space-y-3 p-4' }">
        <h3 class="flex items-center gap-2 text-sm font-semibold">
          <UIcon name="i-lucide-paperclip" class="size-4 text-muted-foreground" aria-hidden="true" />
          Anhänge ({{ attachments.length }})
        </h3>
        <p v-if="!attachments.length" class="text-sm text-muted-foreground">Keine Anhänge verknüpft.</p>
        <ul v-else class="space-y-2">
          <li
            v-for="item in attachments"
            :key="item.id"
            class="flex items-center justify-between gap-2 rounded-xl border border-hairline/80 px-3 py-2"
          >
            <span class="min-w-0 flex-1 truncate text-sm">{{ item.name }}</span>
            <UButton
              color="neutral"
              variant="outline"
              size="xs"
              icon="i-lucide-download"
              @click="emit('download', item)"
            >
              Download
            </UButton>
          </li>
        </ul>
      </UCard>

      <UCard :class="[portalCardClass(), 'rounded-2xl']" :ui="{ body: 'space-y-3 p-4' }">
        <h3 class="flex items-center gap-2 text-sm font-semibold">
          <UIcon name="i-lucide-book-open" class="size-4 text-muted-foreground" aria-hidden="true" />
          Verknüpfte Kursvorlagen ({{ templates.length }})
        </h3>
        <p v-if="!templates.length" class="text-sm text-muted-foreground">Keine Kursvorlagen verknüpft.</p>
        <ul v-else class="flex flex-wrap gap-2">
          <li v-for="tpl in templates" :key="tpl.template_id">
            <UBadge :color="tpl.archived ? 'neutral' : 'info'" variant="soft" class="gap-1">
              <span>{{ tpl.title }}</span>
              <span v-if="tpl.archived" class="text-xs opacity-75">(Archiv)</span>
            </UBadge>
          </li>
        </ul>
      </UCard>
    </div>

    <UModal v-model:open="historyOpen" :ui="{ content: 'max-w-3xl' }">
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-history" class="size-5 text-muted-foreground" aria-hidden="true" />
          <h3 class="font-display text-lg font-semibold">Versionshistorie</h3>
        </div>
      </template>
      <template #body>
        <AsyncState v-if="historyLoading" state="loading" variant="rows" />
        <UAlert v-else-if="historyError" color="error" variant="subtle" role="alert" :title="historyError" />
        <AsyncState v-else-if="!history.length" state="empty" message="Keine Revisionen verfügbar." />
        <div v-else class="space-y-4">
          <UCard
            v-for="rev in history"
            :key="rev.version"
            :class="[portalCardClass(), 'rounded-xl']"
            :ui="{ body: 'space-y-2 p-4' }"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-1.5">
                <UBadge color="neutral" variant="outline" class="tabular-nums">v{{ rev.version }}</UBadge>
                <UBadge :color="rev.published ? 'success' : 'warning'" variant="subtle">
                  {{ rev.published ? 'Veröffentlicht' : 'Entwurf' }}
                </UBadge>
                <UBadge color="neutral" variant="soft" class="uppercase">{{ rev.locale }}</UBadge>
              </div>
              <span class="text-xs text-muted-foreground tabular-nums">
                <template v-if="rev.editor_name">{{ rev.editor_name }} · </template>
                {{ formatDateTimeDe(rev.created_at) }}
              </span>
            </div>
            <p class="font-medium wrap-anywhere">{{ rev.title }}</p>
            <div class="rounded-lg border border-hairline/70 bg-surface-muted/30 p-3 text-sm">
              <ForumDocument v-if="rev.content.content?.length" :node="rev.content" />
              <span v-else class="text-muted-foreground">Leerer Inhalt</span>
            </div>
          </UCard>
        </div>
      </template>
      <template #footer>
        <UButton color="neutral" variant="outline" @click="historyOpen = false">Schließen</UButton>
      </template>
    </UModal>
  </div>
</template>
