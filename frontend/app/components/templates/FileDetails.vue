<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { defineAsyncComponent, ref, shallowRef, onScopeDispose, computed } from 'vue'
import { Download, Link } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Button from '~/components/ui/Button.vue'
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
const text = ref<string>()
const previewOpen = ref(false)
const previewError = ref('')
const previewMessage = ref('')
const previewable =
  item.size_bytes <= 8 * 1024 * 1024 &&
  (['image/jpeg', 'image/webp', 'image/png', 'application/pdf'].includes(item.mime_type) ||
    (item.mime_type === 'text/plain' && item.size_bytes <= 256 * 1024))
const transferable = computed(() => item.status === 'clean' && !!item.current_version_id)
const hasLoadedPreview = computed(() => !!image.value || !!previewUrl.value || text.value !== undefined)
void deletionAccess(ctx)
  .then((access) => {
    if (!ctx.signal.aborted) canDelete.value = access.kinds.includes('document')
  })
  .catch(() => {})
function deleted() {
  deleting.value = false
  emit('saved', 'delete')
}
onScopeDispose(() => {
  controller.abort()
  if (image.value) URL.revokeObjectURL(image.value)
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value)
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
function transfer(preview = false) {
  if (preview && hasLoadedPreview.value) {
    previewError.value = previewMessage.value = ''
    previewOpen.value = true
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
    previewOpen.value = true
    try {
      const bytes = await readDocument(options)
      ctx.signal.throwIfAborted()
      if (item.mime_type === 'text/plain') {
        text.value = await bytes.text()
      } else if (item.mime_type === 'application/pdf') {
        const header = await bytes.slice(0, 5).text()
        ctx.signal.throwIfAborted()
        if (header !== '%PDF-') {
          previewError.value = 'Die PDF-Vorschau ist nicht verfügbar.'
          return
        }
        if (typeof navigator !== 'undefined' && navigator.pdfViewerEnabled === false) {
          previewMessage.value =
            'Dein Browser unterstützt keine eingebettete PDF-Vorschau. Bitte lade die Datei herunter.'
          return
        }
        previewUrl.value = URL.createObjectURL(bytes.slice(0, bytes.size, 'application/pdf'))
      } else {
        image.value = URL.createObjectURL(bytes.slice(0, bytes.size, item.mime_type))
      }
    } catch (cause) {
      if (!ctx.signal.aborted) {
        previewError.value = 'Die Vorschau konnte nicht geladen werden.'
      }
      throw cause
    }
  })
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
      :text="text"
      :error="previewError"
      :message="previewMessage"
      :busy="busy"
      :transferable="transferable"
      @update:open="(value: boolean) => (previewOpen = value)"
      @download="transfer()"
    />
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
          >Vorschau</Button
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
          class="list-row-virtual grid min-w-0 gap-1 border-t pt-2 wrap-anywhere"
        >
          <span>Version {{ entry.version }} · {{ statuses[entry.status] ?? entry.status }}</span>
          <span>{{ entry.original_name }} · {{ formatDateTimeDe(entry.created_at) }}</span>
          <small v-if="entry.sha256">SHA-256 {{ entry.sha256 }}</small>
          <Button
            v-if="entry.status === 'clean' && entry.sha256"
            variant="outline"
            size="sm"
            :disabled="busy"
            @click="downloadOld(entry)"
            >Version {{ entry.version }} laden</Button
          >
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
        <label>Mein Ordner<Input v-model="folder" maxlength="80" /></label>
        <label>Meine Tags (einer pro Zeile)<Textarea v-model="tags" rows="4" /></label>
      </template>
      <label v-else-if="mode === 'rename'">Dateiname<Input v-model="name" maxlength="200" /></label>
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
