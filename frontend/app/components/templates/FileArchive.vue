<script setup lang="ts">
import { ref, shallowRef, onScopeDispose } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import { archivePage, restoreFile, type ArchivedFile } from '~/lib/files'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { RequestContext } from '~/lib/scoped-rpc'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ ctx: RequestContext }>()
const emit = defineEmits<{ restored: [] }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
const rows = shallowRef<ArchivedFile[]>([])
const last = shallowRef<ArchivedFile>()
const more = ref(true)
const busy = ref(false)
const error = ref('')
const selected = ref('')
const notice = ref('')
async function perform(item?: ArchivedFile) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  error.value = notice.value = ''
  try {
    if (item) {
      if (item.id !== selected.value || !rows.value.includes(item)) return
      await restoreFile(ctx, item)
      if (ctx.signal.aborted) return
      rows.value = rows.value.filter((file) => file.id !== item.id)
      selected.value = ''
      notice.value = 'Material wiederhergestellt.'
      emit('restored')
    } else {
      const page = await archivePage(ctx, last.value)
      if (ctx.signal.aborted) return
      rows.value = [...rows.value, ...page]
      last.value = page.at(-1)
      more.value = page.length === 30
    }
  } catch {
    if (!ctx.signal.aborted)
      error.value = item
        ? 'Wiederherstellung nicht bestätigt. Bitte öffne das Archiv erneut.'
        : 'Archiv konnte nicht geladen werden.'
  } finally {
    busy.value = false
  }
}
void perform()
</script>
<template>
  <Card accent="pink" class="grid min-w-0 gap-3 rounded-2xl p-4 text-sm">
    <h3 class="font-display font-semibold">Archivierte persönliche Materialien</h3>
    <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    <p v-if="notice" role="status">{{ notice }}</p>
    <p v-if="!rows.length && !busy && !more">Keine archivierten persönlichen Materialien.</p>
    <article
      v-for="row in rows"
      :key="row.id"
      class="list-row-virtual flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-2"
    >
      <span class="wrap-anywhere">{{ row.original_name }} · {{ formatDateTimeDe(row.archived_at) }}</span>
      <div v-if="selected === row.id" class="flex flex-wrap gap-2">
        <Button size="sm" shape="pill" :disabled="busy" @click="perform(row)"
          >Wiederherstellung bestätigen</Button
        >
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="selected = ''"
          >Abbrechen</Button
        >
      </div>
      <Button v-else size="sm" variant="outline" shape="pill" :disabled="busy" @click="selected = row.id"
        >Wiederherstellen</Button
      >
    </article>
    <p v-if="busy" role="status" class="text-muted-foreground">Wird geladen …</p>
    <InfiniteSentinel v-else-if="more && !error" @visible="perform()" />
    <Button v-else-if="more && error" variant="outline" shape="pill" @click="perform()">
      Erneut versuchen
    </Button>
  </Card>
</template>
