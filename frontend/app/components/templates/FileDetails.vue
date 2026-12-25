<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { defineAsyncComponent, ref, shallowRef, onScopeDispose, computed } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import { abortSignalAny } from '~/lib/abort-signal'
import { downloadDocument, downloadVersion, readDocument } from '~/lib/document-download'
import { deletionAccess } from '~/lib/entity-removal'
import { formatDateTimeDe } from '~/lib/format-cache'
import { assertCurrent } from '~/lib/portal-setup'
import type { RequestContext } from '~/lib/scoped-rpc'
import {
  canArchiveFile,
  canManageLecturerFile,
  currentFile,
  fileLink,
  fileSize,
  kinds,
  scopes,
  statuses,
  pinnedVersion,
  renameFile,
  replacement,
  saveLabels,
  versions,
  type LibraryFile,
  type FileVersion,
} from '~/lib/files'

const FilePreviewDialog = defineAsyncComponent(() => import('~/components/organisms/FilePreviewDialog.vue'))
const FileTransfer = defineAsyncComponent(() => import('~/components/templates/FileTransfer.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const props = defineProps<{ ctx: RequestContext; item: LibraryFile; teaching: boolean }>()
const emit = defineEmits<{ saved: [kind?: 'archive' | 'delete' | 'update'] }>()
const config = useRuntimeConfig().public
const controller = new AbortController()
const ctx = { ...props.ctx, signal: abortSignalAny([props.ctx.signal, controller.signal]) }
const { item } = props
const own = item.owner_id === ctx.session.user.id
const managed = canManageLecturerFile(ctx, item)
const renamable = own || managed
const archivable = canArchiveFile(ctx, item) || managed
const canDelete = ref(false)
const deleting = ref(false)
const mode = ref<'labels' | 'rename' | 'replace' | 'archive'>()
const name = ref(item.original_name)
const folder = ref(item.personal_folder ?? '')
const tags = ref(item.personal_tags?.join('\n') ?? '')
const history = shallowRef<FileVersion[]>()
const more = ref(false)
const busy = ref(false)
const message = ref('')
const error = ref('')
const image = ref('')
const previewUrl = ref('')
const mediaUrl = ref('')
const mediaKind = ref<'audio' | 'video'>()
const mediaOpen = ref(false)
const text = ref<string>()
const previewOpen = ref(false)
const previewError = ref('')
const previewMessage = ref('')
const versionPreview = shallowRef<FileVersion>()
const versionImage = ref('')
const versionPreviewUrl = ref('')
const versionMediaUrl = ref('')
const versionMediaKind = ref<'audio' | 'video'>()
const versionMediaOpen = ref(false)
const versionText = ref<string>()
const versionPreviewOpen = ref(false)
const versionPreviewError = ref('')
const versionPreviewMessage = ref('')
const copiedSha = ref('')
let copiedShaTimer: ReturnType<typeof setTimeout> | undefined

const imageMimes = new Set(['image/jpeg', 'image/webp', 'image/png', 'image/gif', 'image/svg+xml'])
const textMimes = new Set(['text/plain', 'text/csv', 'text/markdown', 'application/json'])
const isAudio = computed(() => item.mime_type.startsWith('audio/'))
const isVideo = computed(() => item.mime_type.startsWith('video/'))
const isText = computed(() => textMimes.has(item.mime_type))
const previewable =
  item.size_bytes <= 8 * 1024 * 1024 &&
  (imageMimes.has(item.mime_type) ||
    item.mime_type === 'application/pdf' ||
    item.mime_type.startsWith('audio/') ||
    item.mime_type.startsWith('video/') ||
    (textMimes.has(item.mime_type) && item.size_bytes <= 256 * 1024))
const transferable = computed(() => item.status === 'clean' && !!item.current_version_id)
const hasLoadedPreview = computed(
  () => !!image.value || !!previewUrl.value || !!mediaUrl.value || text.value !== undefined,
)
void deletionAccess(ctx)
  .then((access) => {
    if (!ctx.signal.aborted) canDelete.value = access.kinds.includes('document')
  })
  .catch(() => {})
function deleted() {
  deleting.value = false
  emit('saved', 'delete')
}
function revokePreviews() {
  if (image.value) {
    URL.revokeObjectURL(image.value)
    image.value = ''
  }
  if (previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
  if (mediaUrl.value) {
    URL.revokeObjectURL(mediaUrl.value)
    mediaUrl.value = ''
  }
  text.value = undefined
  mediaKind.value = undefined
}
function revokeVersionPreviews() {
  if (versionImage.value) {
    URL.revokeObjectURL(versionImage.value)
    versionImage.value = ''
  }
  if (versionPreviewUrl.value) {
    URL.revokeObjectURL(versionPreviewUrl.value)
    versionPreviewUrl.value = ''
  }
  if (versionMediaUrl.value) {
    URL.revokeObjectURL(versionMediaUrl.value)
    versionMediaUrl.value = ''
  }
  versionText.value = undefined
  versionMediaKind.value = undefined
}
function onVersionPreviewOpen(open: boolean) {
  versionPreviewOpen.value = open
  if (!open) {
    revokeVersionPreviews()
    versionPreviewError.value = versionPreviewMessage.value = ''
    versionPreview.value = undefined
  }
}
function onVersionMediaOpen(open: boolean) {
  versionMediaOpen.value = open
  if (!open) {
    revokeVersionPreviews()
    versionPreviewError.value = ''
    versionPreview.value = undefined
  }
}
const versionPreviewItem = computed<LibraryFile>(() =>
  versionPreview.value
    ? {
        ...item,
        original_name: `${versionPreview.value.original_name} (Version ${versionPreview.value.version})`,
      }
    : item,
)
onScopeDispose(() => {
  controller.abort()
  clearTimeout(copiedShaTimer)
  revokePreviews()
  revokeVersionPreviews()
})
async function run(action: () => Promise<void>) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  message.value = error.value = ''
  try {
    await action()
  } catch {
    if (!ctx.signal.aborted)
      error.value = 'Aktion nicht bestätigt. Bitte prüfe die Datei und deine Zugriffsrechte.'
  } finally {
    busy.value = false
  }
}
async function readPreviewPayload(bytes: Blob, mimeType: string) {
  if (textMimes.has(mimeType)) {
    const raw = await bytes.text()
    ctx.signal.throwIfAborted()
    if (mimeType === 'application/json') {
      try {
        return { kind: 'text' as const, text: JSON.stringify(JSON.parse(raw), null, 2) }
      } catch {
        return { kind: 'text' as const, text: raw }
      }
    }
    return { kind: 'text' as const, text: raw }
  }
  if (mimeType === 'application/pdf') {
    const header = await bytes.slice(0, 5).text()
    ctx.signal.throwIfAborted()
    if (header !== '%PDF-') {
      return { kind: 'error' as const, error: 'Die PDF-Vorschau ist nicht verfügbar.' }
    }
    if (typeof navigator !== 'undefined' && navigator.pdfViewerEnabled === false) {
      return {
        kind: 'message' as const,
        message: 'Dein Browser unterstützt keine eingebettete PDF-Vorschau. Bitte lade die Datei herunter.',
      }
    }
    return { kind: 'pdf' as const, url: URL.createObjectURL(bytes.slice(0, bytes.size, 'application/pdf')) }
  }
  if (mimeType.startsWith('audio/') || mimeType.startsWith('video/')) {
    return {
      kind: 'media' as const,
      mediaKind: mimeType.startsWith('audio/') ? ('audio' as const) : ('video' as const),
      url: URL.createObjectURL(bytes.slice(0, bytes.size, mimeType)),
    }
  }
  if (imageMimes.has(mimeType)) {
    // Render all images (including image/svg+xml) exclusively through <img> so scripts never execute.
    return { kind: 'image' as const, url: URL.createObjectURL(bytes.slice(0, bytes.size, mimeType)) }
  }
  return { kind: 'none' as const }
}
async function renderPreviewBlob(bytes: Blob, mimeType: string) {
  const payload = await readPreviewPayload(bytes, mimeType)
  revokePreviews()
  if (payload.kind === 'text') {
    text.value = payload.text
    previewOpen.value = true
  } else if (payload.kind === 'error') {
    previewError.value = payload.error
    previewOpen.value = true
  } else if (payload.kind === 'message') {
    previewMessage.value = payload.message
    previewOpen.value = true
  } else if (payload.kind === 'pdf') {
    previewUrl.value = payload.url
    previewOpen.value = true
  } else if (payload.kind === 'media') {
    mediaKind.value = payload.mediaKind
    mediaUrl.value = payload.url
    mediaOpen.value = true
  } else if (payload.kind === 'image') {
    image.value = payload.url
    previewOpen.value = true
  }
}
async function renderVersionPreviewBlob(bytes: Blob, mimeType: string) {
  const payload = await readPreviewPayload(bytes, mimeType)
  revokeVersionPreviews()
  if (payload.kind === 'text') {
    versionText.value = payload.text
    versionPreviewOpen.value = true
  } else if (payload.kind === 'error') {
    versionPreviewError.value = payload.error
    versionPreviewOpen.value = true
  } else if (payload.kind === 'message') {
    versionPreviewMessage.value = payload.message
    versionPreviewOpen.value = true
  } else if (payload.kind === 'pdf') {
    versionPreviewUrl.value = payload.url
    versionPreviewOpen.value = true
  } else if (payload.kind === 'media') {
    versionMediaKind.value = payload.mediaKind
    versionMediaUrl.value = payload.url
    versionMediaOpen.value = true
  } else if (payload.kind === 'image') {
    versionImage.value = payload.url
    versionPreviewOpen.value = true
  }
}
function transfer(preview = false) {
  if (preview && hasLoadedPreview.value) {
    previewError.value = previewMessage.value = ''
    if (isAudio.value || isVideo.value) mediaOpen.value = true
    else previewOpen.value = true
    return Promise.resolve()
  }
  return run(async () => {
    if (!item.current_version_id || !transferable.value) return
    const options = {
      ...ctx,
      config,
      documentId: item.id,
      expectedVersionId: item.current_version_id,
      roomId: item.room_id ?? undefined,
      ownerId: item.owner_id,
    }
    if (!preview) return downloadDocument(options)
    if (!previewable) return
    previewError.value = previewMessage.value = ''
    if (isAudio.value || isVideo.value) mediaOpen.value = true
    else previewOpen.value = true
    try {
      const bytes = await readDocument(options)
      ctx.signal.throwIfAborted()
      await renderPreviewBlob(bytes, item.mime_type)
    } catch {
      if (!ctx.signal.aborted) {
        previewError.value = 'Die Vorschau konnte nicht geladen werden.'
      }
    }
  })
}
function previewVersion(version: FileVersion) {
  return run(async () => {
    if (!previewable) return
    revokeVersionPreviews()
    versionPreview.value = version
    versionPreviewError.value = versionPreviewMessage.value = ''
    if (isAudio.value || isVideo.value) versionMediaOpen.value = true
    else versionPreviewOpen.value = true
    try {
      const target = await pinnedVersion(ctx, item, version)
      const bytes = await readDocument({
        ...ctx,
        config,
        documentId: target.documentId,
        expectedVersionId: target.versionId,
        roomId: item.room_id ?? undefined,
        ownerId: item.owner_id,
      })
      ctx.signal.throwIfAborted()
      await renderVersionPreviewBlob(bytes, item.mime_type)
    } catch {
      if (!ctx.signal.aborted) {
        versionPreviewError.value = 'Die Versionsvorschau konnte nicht geladen werden.'
      }
    }
  })
}
async function copySha(sha: string) {
  try {
    await navigator.clipboard.writeText(sha)
    copiedSha.value = sha
    clearTimeout(copiedShaTimer)
    copiedShaTimer = setTimeout(() => {
      if (copiedSha.value === sha) copiedSha.value = ''
    }, 1800)
  } catch {
    copiedSha.value = ''
  }
}
function copy() {
  return run(async () => {
    await currentFile(ctx, item)
    await assertCurrent(ctx.client, ctx.session)
    ctx.signal.throwIfAborted()
    await navigator.clipboard.writeText(fileLink(new URL('/files', window.location.href).href, item.id))
    message.value = 'Link kopiert. Nur Personen mit bestehendem Zugriff können die Datei öffnen.'
  })
}
function loadVersions() {
  return run(async () => {
    const page = await versions(ctx, item.id, history.value?.at(-1)?.version)
    history.value = [...(history.value ?? []), ...page]
    more.value = page.length === 250
  })
}
function downloadOld(version: FileVersion) {
  return run(async () => {
    const target = await pinnedVersion(ctx, item, version)
    await downloadVersion({ ...ctx, config, ...target })
  })
}
function save() {
  return run(async () => {
    if (mode.value === 'labels') {
      await saveLabels(
        ctx,
        item,
        folder.value,
        tags.value
          .split('\n')
          .map((t) => t.trim())
          .filter(Boolean),
      )
      if (!ctx.signal.aborted) emit('saved', 'update')
    } else if (mode.value === 'rename' || mode.value === 'archive') {
      const archiving = mode.value === 'archive'
      await renameFile(ctx, item, name.value, archiving, { managed })
      if (!ctx.signal.aborted) emit('saved', archiving ? 'archive' : 'update')
    }
  })
}
</script>
<template>
  <div class="grid min-w-0 gap-4 text-sm">
    <div class="grid gap-1 wrap-anywhere">
      <strong>{{ item.original_name }}</strong>
      <span>{{ kinds[item.kind as keyof typeof kinds] ?? item.kind }} · {{ scopes[item.scope] }}</span>
      <span>{{ statuses[item.status] ?? item.status }} · {{ fileSize(item.size_bytes) }}</span>
      <span>{{ item.mime_type }} · {{ formatDateTimeDe(item.created_at) }}</span>
      <span v-if="item.personal_folder">{{ item.personal_folder }}</span>
      <span v-if="item.personal_tags?.length">{{ item.personal_tags.join(' · ') }}</span>
    </div>
    <FilePreviewDialog
      v-if="previewOpen"
      :open="previewOpen"
      :item="item"
      :image="image"
      :preview-url="previewUrl"
      :text="isText || text !== undefined ? text : undefined"
      :error="previewError"
      :message="previewMessage"
      :busy="busy"
      :transferable="transferable"
      @update:open="(value: boolean) => (previewOpen = value)"
      @download="transfer()"
    />
    <UModal
      :open="mediaOpen"
      :title="item.original_name"
      :description="`${item.mime_type} · ${fileSize(item.size_bytes)}`"
      :ui="{
        content: 'max-h-[min(92dvh,56rem)] w-[calc(100%-2rem)] sm:max-w-[60rem]',
        body: 'overflow-y-auto overscroll-contain',
      }"
      @update:open="(value: boolean) => (mediaOpen = value)"
    >
      <template #body>
        <div class="grid gap-3">
          <UAlert v-if="previewError" color="error" variant="soft" role="alert" :description="previewError" />
          <p v-else-if="busy && !mediaUrl" role="status" class="py-8 text-center text-muted">
            Vorschau wird geladen …
          </p>
          <audio v-else-if="mediaKind === 'audio' && mediaUrl" controls :src="mediaUrl" class="w-full" />
          <video
            v-else-if="mediaKind === 'video' && mediaUrl"
            controls
            :src="mediaUrl"
            class="max-h-[70dvh] w-full rounded-xl border border-hairline"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            v-if="transferable"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            :disabled="busy"
            @click="transfer()"
          >
            Herunterladen
          </UButton>
          <UButton color="primary" variant="solid" @click="mediaOpen = false">Schließen</UButton>
        </div>
      </template>
    </UModal>
    <FilePreviewDialog
      v-if="versionPreviewOpen"
      :open="versionPreviewOpen"
      :item="versionPreviewItem"
      :image="versionImage"
      :preview-url="versionPreviewUrl"
      :text="isText || versionText !== undefined ? versionText : undefined"
      :error="versionPreviewError"
      :message="versionPreviewMessage"
      :busy="busy"
      :transferable="Boolean(versionPreview?.status === 'clean' && versionPreview?.sha256)"
      @update:open="onVersionPreviewOpen"
      @download="versionPreview && downloadOld(versionPreview)"
    />
    <UModal
      :open="versionMediaOpen"
      :title="versionPreviewItem.original_name"
      :description="`${item.mime_type} · ${fileSize(item.size_bytes)}`"
      :ui="{
        content: 'max-h-[min(92dvh,56rem)] w-[calc(100%-2rem)] sm:max-w-[60rem]',
        body: 'overflow-y-auto overscroll-contain',
      }"
      @update:open="onVersionMediaOpen"
    >
      <template #body>
        <div class="grid gap-3">
          <UAlert
            v-if="versionPreviewError"
            color="error"
            variant="soft"
            role="alert"
            :description="versionPreviewError"
          />
          <p v-else-if="busy && !versionMediaUrl" role="status" class="py-8 text-center text-muted">
            Vorschau wird geladen …
          </p>
          <audio
            v-else-if="versionMediaKind === 'audio' && versionMediaUrl"
            controls
            :src="versionMediaUrl"
            class="w-full"
          />
          <video
            v-else-if="versionMediaKind === 'video' && versionMediaUrl"
            controls
            :src="versionMediaUrl"
            class="max-h-[70dvh] w-full rounded-xl border border-hairline"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            v-if="versionPreview?.status === 'clean' && versionPreview?.sha256"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            :disabled="busy"
            @click="downloadOld(versionPreview)"
          >
            Herunterladen
          </UButton>
          <UButton color="primary" variant="solid" @click="onVersionMediaOpen(false)">Schließen</UButton>
        </div>
      </template>
    </UModal>
    <PermanentDeletionDialog
      v-if="canDelete && deleting"
      :open="deleting"
      :ctx="ctx"
      kind="document"
      :target-id="item.id"
      :target-label="item.original_name"
      @update:open="(value: boolean) => (deleting = value)"
      @deleted="deleted"
    />
    <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    <p v-if="message" role="status">{{ message }}</p>
    <template v-if="!mode">
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="transferable"
          color="primary"
          variant="solid"
          icon="i-lucide-download"
          :disabled="busy"
          @click="transfer()"
          >Herunterladen</UButton
        >
        <UButton color="neutral" variant="outline" icon="i-lucide-link" :disabled="busy" @click="copy"
          >Link kopieren</UButton
        >
        <UButton
          v-if="previewable && transferable"
          color="neutral"
          variant="outline"
          icon="i-lucide-eye"
          :disabled="busy"
          @click="transfer(true)"
          >Vorschau</UButton
        >
        <UButton
          v-if="item.personal_version !== undefined"
          color="neutral"
          variant="outline"
          :disabled="busy"
          @click="mode = 'labels'"
          >Ordner und Tags</UButton
        >
        <UButton v-if="renamable" color="neutral" variant="outline" :disabled="busy" @click="mode = 'rename'"
          >Umbenennen</UButton
        >
        <UButton
          v-if="replacement(ctx, item, teaching)"
          color="neutral"
          variant="outline"
          :disabled="busy"
          @click="mode = 'replace'"
          >Neue Version</UButton
        >
        <UButton
          v-if="archivable"
          color="neutral"
          variant="outline"
          :disabled="busy"
          @click="mode = 'archive'"
          >Archivieren</UButton
        >
        <UButton v-if="canDelete" color="error" variant="solid" :disabled="busy" @click="deleting = true"
          >Endgültig löschen</UButton
        >
      </div>
      <UButton v-if="!history" color="neutral" variant="soft" :disabled="busy" @click="loadVersions"
        >Versionen anzeigen</UButton
      >
      <section v-else class="grid min-w-0 gap-3">
        <strong>Versionen</strong>
        <p v-if="!history.length">Keine sichtbaren Versionen.</p>
        <article
          v-for="entry in history"
          :key="entry.id"
          class="list-row-virtual grid min-w-0 gap-1.5 border-t pt-2 wrap-anywhere"
        >
          <span>Version {{ entry.version }} · {{ statuses[entry.status] ?? entry.status }}</span>
          <span>{{ entry.original_name }} · {{ formatDateTimeDe(entry.created_at) }}</span>
          <div v-if="entry.sha256" class="flex flex-wrap items-center gap-1.5">
            <small class="font-mono text-xs text-muted">SHA-256 {{ entry.sha256 }}</small>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="xs"
              square
              :icon="copiedSha === entry.sha256 ? 'i-lucide-check' : 'i-lucide-copy'"
              class="size-6 min-h-6 shrink-0 justify-center rounded-full"
              :aria-label="'SHA-256 für Version ' + entry.version + ' kopieren'"
              @click="copySha(entry.sha256)"
            />
          </div>
          <div v-if="entry.status === 'clean' && entry.sha256" class="flex flex-wrap gap-2">
            <UButton color="neutral" variant="outline" size="sm" :disabled="busy" @click="downloadOld(entry)"
              >Version {{ entry.version }} laden</UButton
            >
            <UButton
              v-if="previewable"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-eye"
              :disabled="busy"
              @click="previewVersion(entry)"
              >Vorschau</UButton
            >
          </div>
        </article>
        <InfiniteSentinel v-if="more && !busy && !error" @visible="loadVersions" />
        <UButton
          v-else-if="more && error"
          color="neutral"
          variant="outline"
          :disabled="busy"
          @click="loadVersions"
          >Weitere Versionen erneut laden</UButton
        >
      </section>
    </template>
    <template v-else>
      <FileTransfer
        v-if="mode === 'replace'"
        :ctx="ctx"
        :item="item"
        :teaching="teaching"
        @saved="emit('saved', 'update')"
      />
      <template v-else-if="mode === 'labels'">
        <label class="grid gap-1 text-sm font-medium"
          >Mein Ordner<UInput
            :model-value="folder"
            maxlength="80"
            class="w-full"
            @update:model-value="folder = String($event ?? '')"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Meine Tags (einer pro Zeile)<UTextarea
            :model-value="tags"
            :rows="4"
            class="w-full"
            @update:model-value="tags = String($event ?? '')"
        /></label>
      </template>
      <label v-else-if="mode === 'rename'" class="grid gap-1 text-sm font-medium"
        >Dateiname<UInput
          :model-value="name"
          maxlength="200"
          class="w-full"
          @update:model-value="name = String($event ?? '')"
      /></label>
      <p v-else>
        Diese Datei wird archiviert und aus der aktiven Dateibibliothek entfernt. Persönliche Materialien
        können im Archiv wiederhergestellt werden.
      </p>
      <UButton
        v-if="mode !== 'replace'"
        :color="mode === 'archive' ? 'error' : 'primary'"
        variant="solid"
        :disabled="busy"
        @click="save"
        >{{ mode === 'archive' ? 'Archivierung bestätigen' : 'Speichern' }}</UButton
      >
      <UButton color="neutral" variant="outline" :disabled="busy" @click="mode = undefined"
        >Abbrechen</UButton
      >
    </template>
  </div>
</template>
