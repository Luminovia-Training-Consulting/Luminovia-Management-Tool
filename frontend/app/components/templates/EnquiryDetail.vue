<script setup lang="ts">
import { ArrowLeft } from 'lucide-vue-next'
import { ref, shallowRef, watch, computed } from 'vue'
import { useRouter } from '#app'
import { RouterLink } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import EnquiryInfo from '~/components/organisms/EnquiryInfo.vue'
import EnquiryDecision from '~/components/organisms/EnquiryDecision.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { commandFailure, requestKey } from '~/lib/review-command'
import {
  choices,
  nextEnquiryStatuses,
  permittedActions,
  fetchDirectory,
  fetchEnquiry,
  decideEnquiry,
  type Decision,
  type Enquiry,
} from '~/lib/enquiry-desk'
const props = defineProps<{ id: string }>()
const router = useRouter()
const { permissions } = usePortalAuth()
const { request, online, refresh } = useScopedRpc(() => permissions.value.includes('organisations.manage'))
const canPlan = computed(
  () => permissions.value.includes('courses.manage') && permissions.value.includes('jobs.manage'),
)
const { value: item, state } = useScopedRead(request, () => props.id, fetchEnquiry, 30_000)
const { value: directory, state: contextState } = useScopedRead(request, () => props.id, fetchDirectory)
const editing = shallowRef<Enquiry>()
const form = ref<Decision>()
const busy = ref(false)
const failure = ref<ReturnType<typeof commandFailure>>()
const notice = ref('')
let key = requestKey()
watch(
  [request, () => props.id],
  () => {
    key = requestKey()
    form.value = editing.value = failure.value = undefined
    busy.value = false
    notice.value = ''
  },
  { flush: 'sync' },
)
function open(row: Enquiry, action: Decision['action']) {
  if (busy.value) return
  editing.value = row
  const value =
    action === 'assign'
      ? row.responsible_id
      : action === 'link_customer'
        ? row.organisation_id
        : action === 'status'
          ? nextEnquiryStatuses(row.status)[0]
          : ''
  form.value = { action, note: '', value: value ?? '' }
  notice.value = ''
  failure.value = undefined
}
async function submit() {
  const rpc = request.value,
    row = editing.value,
    options = directory.value,
    input = form.value
  if (
    !rpc ||
    !row ||
    !options ||
    !input ||
    row.version !== item.value?.version ||
    busy.value ||
    (failure.value && ['denied', 'conflict'].includes(failure.value.key))
  )
    return
  busy.value = true
  try {
    const path = await decideEnquiry(
      rpc,
      row,
      options,
      canPlan.value,
      input,
      key([row.id, row.version, input]),
    )
    if (rpc !== request.value || row !== editing.value) return
    if (path) await router.push(path)
    else {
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
  <div class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      eyebrow="Kundenanfragen"
      :title="item?.payload.topic ?? 'Anfragedetails'"
      :description="item?.payload.company_name"
    >
      <template #actions>
        <Button as-child variant="outline" shape="pill">
          <RouterLink to="/enquiries"><ArrowLeft aria-hidden="true" />Alle Anfragen</RouterLink>
        </Button>
      </template>
    </PageHeader>
    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <AsyncState
      v-if="!online"
      state="unavailable"
      message="Anfragen sind nur online verfügbar."
      @retry="refresh"
    />
    <AsyncState v-else-if="!item || !directory" :state="!item ? state : contextState" @retry="refresh" />
    <template v-else>
      <div class="grid min-w-0 items-start gap-4 xl:grid-cols-[minmax(0,1fr)_17rem]">
        <EnquiryInfo :item="item" :directory="directory" />
        <Card accent="peach" class="grid gap-2 rounded-2xl">
          <h3 class="mb-1 font-display text-lg font-bold tracking-tight">Anfrage bearbeiten</h3>
          <Button
            v-for="action in permittedActions(item, directory, canPlan)"
            :key="action"
            shape="pill"
            :variant="action === 'convert' ? 'brand' : 'outline'"
            :disabled="busy"
            @click="open(item, action)"
            >{{ choices[action] }}</Button
          >
        </Card>
      </div>
      <EnquiryDecision
        v-if="editing && form"
        v-model="form"
        :stale="item.version !== editing.version"
        :item="editing"
        :directory="directory"
        :can-plan="canPlan"
        :busy="busy"
        :failure="failure"
        @close="editing = undefined"
        @reload="refresh"
        @submit="submit"
      />
    </template>
  </div>
</template>
