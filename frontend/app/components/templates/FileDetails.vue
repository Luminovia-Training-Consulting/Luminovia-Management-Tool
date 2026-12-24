<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { defineAsyncComponent, ref, shallowRef, onScopeDispose, computed } from 'vue'
import { Check, Copy, Download, Eye, Link } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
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
const ctx = { ...props.ctx, signal: AbortSignal.any([props.ctx.signal, controller.signal]) }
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
onScopeDispose(() => {
  controller.abort()
  clearTimeout(copiedShaTimer)
  revokePreviews()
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
async function renderPreviewBlob(bytes: Blob, mimeType: string) {
  revokePreviews()
  if (textMimes.has(mimeType)) {
    const raw = await bytes.text()
    ctx.signal.throwIfAborted()
    if (mimeType === 'application/json') {
      try {
        text.value = JSON.stringify(JSON.parse(raw), null, 2)
      } catch {
        text.value = raw
      }
    } else {
      text.value = raw
    }
    previewOpen.value = true
  } else if (mimeType === 'application/pdf') {
    const header = await bytes.slice(0, 5).text()
    ctx.signal.throwIfAborted()
    if (header !== '%PDF-') {
      previewError.value = 'Die PDF-Vorschau ist nicht verfügbar.'
      previewOpen.value = true
      return
    }
    if (typeof navigator !== 'undefined' && navigator.pdfViewerEnabled === false) {
      previewMessage.value =
        'Dein Browser unterstützt keine eingebettete PDF-Vorschau. Bitte lade die Datei herunter.'
      previewOpen.value = true
      return
    }
    previewUrl.value = URL.createObjectURL(bytes.slice(0, bytes.size, 'application/pdf'))
    previewOpen.value = true
  } else if (mimeType.startsWith('audio/') || mimeType.startsWith('video/')) {
    mediaKind.value = mimeType.startsWith('audio/') ? 'audio' : 'video'
    mediaUrl.value = URL.createObjectURL(bytes.slice(0, bytes.size, mimeType))
    mediaOpen.value = true
  } else if (imageMimes.has(mimeType)) {
    // Render all images (including image/svg+xml) exclusively through <img> so scripts never execute.
    image.value = URL.createObjectURL(bytes.slice(0, bytes.size, mimeType))
    previewOpen.value = true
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
    previewError.value = previewMessage.value = ''
    if (isAudio.value || isVideo.value) mediaOpen.value = true
    else previewOpen.value = true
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
      await renderPreviewBlob(bytes, item.mime_type)
    } catch {
      if (!ctx.signal.aborted) {
        previewError.value = 'Die Versionsvorschau konnte nicht geladen werden.'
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
    <Dialog
      v-if="mediaOpen"
      :open="mediaOpen"
      :title="item.original_name"
      :description="`${item.mime_type} · ${fileSize(item.size_bytes)}`"
      class="max-h-[min(92dvh,56rem)] w-[min(60rem,calc(100%-2rem))]"
      @update:open="(value: boolean) => (mediaOpen = value)"
    >
      <div class="grid gap-3">
        <Alert v-if="previewError" tone="destructive">{{ previewError }}</Alert>
        <p v-else-if="busy && !mediaUrl" role="status" class="py-8 text-center text-muted-foreground">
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
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button v-if="transferable" variant="outline" :disabled="busy" @click="transfer()">
            <Download aria-hidden="true" />Herunterladen
          </Button>
          <Button @click="mediaOpen = false">Schließen</Button>
        </div>
      </template>
    </Dialog>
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
        <Button v-if="transferable" :disabled="busy" @click="transfer()"
          ><Download aria-hidden="true" />Herunterladen</Button
        >
        <Button variant="outline" :disabled="busy" @click="copy"
          ><Link aria-hidden="true" />Link kopieren</Button
        >
        <Button v-if="previewable && transferable" variant="outline" :disabled="busy" @click="transfer(true)"
          ><Eye aria-hidden="true" />Vorschau</Button
        >
        <Button
          v-if="item.personal_version !== undefined"
          variant="outline"
          :disabled="busy"
          @click="mode = 'labels'"
          >Ordner und Tags</Button
        >
        <Button v-if="renamable" variant="outline" :disabled="busy" @click="mode = 'rename'"
          >Umbenennen</Button
        >
        <Button
          v-if="replacement(ctx, item, teaching)"
          variant="outline"
          :disabled="busy"
          @click="mode = 'replace'"
          >Neue Version</Button
        >
        <Button v-if="archivable" variant="outline" :disabled="busy" @click="mode = 'archive'"
          >Archivieren</Button
        >
        <Button v-if="canDelete" variant="destructive" :disabled="busy" @click="deleting = true"
          >Endgültig löschen</Button
        >
      </div>
      <Button v-if="!history" variant="secondary" :disabled="busy" @click="loadVersions"
        >Versionen anzeigen</Button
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
            <small class="font-mono text-xs text-muted-foreground">SHA-256 {{ entry.sha256 }}</small>
            <Button
              type="button"
              variant="ghost"
              size="icon"
              class="size-6 shrink-0 rounded-full"
              :aria-label="'SHA-256 für Version ' + entry.version + ' kopieren'"
              @click="copySha(entry.sha256)"
            >
              <Check v-if="copiedSha === entry.sha256" class="size-3" aria-hidden="true" />
              <Copy v-else class="size-3" aria-hidden="true" />
            </Button>
          </div>
          <div v-if="entry.status === 'clean' && entry.sha256" class="flex flex-wrap gap-2">
            <Button variant="outline" size="sm" :disabled="busy" @click="downloadOld(entry)"
              >Version {{ entry.version }} laden</Button
            >
            <Button
              v-if="previewable"
              variant="outline"
              size="sm"
              :disabled="busy"
              @click="previewVersion(entry)"
              ><Eye aria-hidden="true" />Vorschau</Button
            >
          </div>
        </article>
        <InfiniteSentinel v-if="more && !busy && !error" @visible="loadVersions" />
        <Button v-else-if="more && error" variant="outline" :disabled="busy" @click="loadVersions"
          >Weitere Versionen erneut laden</Button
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
          >Mein Ordner<Input v-model="folder" maxlength="80"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Meine Tags (einer pro Zeile)<Textarea v-model="tags" rows="4"
        /></label>
      </template>
      <label v-else-if="mode === 'rename'" class="grid gap-1 text-sm font-medium"
        >Dateiname<Input v-model="name" maxlength="200"
      /></label>
      <p v-else>
        Diese Datei wird archiviert und aus der aktiven Dateibibliothek entfernt. Persönliche Materialien
        können im Archiv wiederhergestellt werden.
      </p>
      <Button
        v-if="mode !== 'replace'"
        :variant="mode === 'archive' ? 'destructive' : 'default'"
        :disabled="busy"
        @click="save"
        >{{ mode === 'archive' ? 'Archivierung bestätigen' : 'Speichern' }}</Button
      >
      <Button variant="outline" :disabled="busy" @click="mode = undefined">Abbrechen</Button>
    </template>
  </div>
</template>
