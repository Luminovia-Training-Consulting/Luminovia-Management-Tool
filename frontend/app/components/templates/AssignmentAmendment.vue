<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { useRouter } from '#app'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useScopedRead } from '~/composables/useScopedRead'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { invalidatePortalQueries } from '~/lib/query-client'
import { requestKey, commandFailure } from '~/lib/review-command'
import {
  fetchChange,
  createForm,
  saveChange,
  decideChange,
  type AssignmentChange,
  type ChangeForm,
  type Decision,
} from '~/lib/assignment-changes'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AssignmentDecision from '~/components/organisms/AssignmentDecision.vue'
import AssignmentComparison from '~/components/organisms/AssignmentComparison.vue'
const AssignmentEditor = defineAsyncComponent(() => import('~/components/organisms/AssignmentEditor.vue'))
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ id: string }>()
const { permissions } = usePortalAuth()
const router = useRouter()
const manage = computed(() => permissions.value.includes('jobs.manage'))
const { request, online, refresh } = useScopedRpc()
const { value: item, state } = useScopedRead(request, () => props.id, fetchChange, 30_000, {
  cacheKey: 'assignment-amendment',
})
const editing = shallowRef<AssignmentChange>()
const action = ref<Decision>()
const note = ref(''),
  consent = ref(false)
const draft = ref<ChangeForm>()
const busy = ref(false)
const failure = ref<ReturnType<typeof commandFailure>>()
const notice = ref('')
let key = requestKey()
watch(
  [request, () => props.id],
  () => {
    key = requestKey()
    editing.value = draft.value = action.value = failure.value = undefined
    busy.value = consent.value = false
    notice.value = note.value = ''
  },
  { flush: 'sync' },
)
function start(row: AssignmentChange, decision?: Decision) {
  if (busy.value) return
  editing.value = row
  action.value = decision
  draft.value = decision ? undefined : createForm(row)
  note.value =
    decision === 'apply_direct_correction' && (row.direct_fee_correction || row.direct_schedule_correction)
      ? row.reason
      : ''
  notice.value = ''
  failure.value = undefined
  consent.value = false
}
function closeEditor() {
  editing.value = undefined
  draft.value = undefined
  action.value = undefined
  note.value = ''
  consent.value = false
  failure.value = undefined
}
async function submit() {
  const row = editing.value,
    rpc = request.value
  if (
    !row ||
    !rpc ||
    busy.value ||
    row.version !== item.value?.version ||
    (failure.value && ['denied', 'conflict'].includes(failure.value.key))
  )
    return
  busy.value = true
  try {
    const requestId = key([row.id, row.version, action.value, note.value, draft.value])
    const id = draft.value
      ? await saveChange(rpc, row, draft.value, manage.value, requestId)
      : action.value
        ? await decideChange(rpc, row, action.value, note.value, consent.value, requestId)
        : undefined
    if (rpc !== request.value || row !== editing.value || !id) return
    closeEditor()
    invalidatePortalQueries('sr:')
    invalidatePortalQueries('agenda')
    invalidatePortalQueries('course-')
    if (id !== props.id) await router.replace('/changes/' + id)
    else {
      item.value = undefined
      refresh()
      notice.value = 'Änderung bestätigt.'
    }
  } catch (error) {
    if (rpc !== request.value || row !== editing.value) return
    failure.value = commandFailure(error)
    if (failure.value.key === 'denied') refresh()
  } finally {
    if (rpc === request.value) busy.value = false
  }
}
</script>
<template>
  <div class="grid gap-4">
    <PageHeader
      :level="2"
      accent="yellow"
      eyebrow="Auftragsänderungen"
      :title="item?.original.title ?? 'Änderungsfall'"
      description="Vergleiche aktuellen Stand und Änderungsvorschlag vor deiner Entscheidung."
    >
      <template #actions>
        <UButton
          color="neutral"
          variant="outline"
          icon="i-lucide-arrow-left"
          class="rounded-full"
          :to="
            item && ['withdrawn', 'applied', 'rejected'].includes(item.status)
              ? '/changes?view=history'
              : '/changes'
          "
        >
          Alle Änderungen
        </UButton>
      </template>
    </PageHeader>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <AsyncState v-if="!item" :state="online ? state : 'unavailable'" @retry="refresh" />
    <template v-else>
      <AssignmentComparison :item="item" :busy="busy" @edit="start(item)" @decide="start(item, $event)" />
      <AssignmentEditor
        v-if="editing && draft"
        v-model="draft"
        :item="editing"
        :stale="item.version !== editing.version"
        :manage="manage"
        :busy="busy"
        :failure="failure"
        @close="closeEditor"
        @save="submit"
        @refresh="refresh"
      />
      <AssignmentDecision
        v-else-if="editing && action"
        v-model:note="note"
        v-model:consent="consent"
        :item="editing"
        :action="action"
        :stale="item.version !== editing.version"
        :busy="busy"
        :failure="failure"
        @close="closeEditor"
        @save="submit"
        @refresh="refresh"
      />
    </template>
  </div>
</template>
