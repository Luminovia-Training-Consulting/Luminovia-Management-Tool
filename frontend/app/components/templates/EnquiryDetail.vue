<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRouter } from '#app'
import PageHeader from '~/components/atoms/PageHeader.vue'
import EnquiryInfo from '~/components/organisms/EnquiryInfo.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { portalCardClass } from '~/lib/tones'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { invalidateDomainQueries } from '~/lib/query-client'
import { commandFailure, requestKey, shortInstant } from '~/lib/review-command'
import {
  choices,
  nextEnquiryStatuses,
  permittedActions,
  statuses,
  fetchDirectory,
  fetchEnquiry,
  decideEnquiry,
  type Decision,
  type Enquiry,
} from '~/lib/enquiry-desk'

const EnquiryDecision = defineAsyncComponent(() => import('~/components/organisms/EnquiryDecision.vue'))

const cannedNotes = [
  'Erstkontakt per E-Mail erfolgt.',
  'Rückfrage zu Terminen und Teilnehmendenzahl gestellt.',
  'Angebot in Vorbereitung.',
  'Wartet auf Freigabe durch Unternehmen.',
] as const

const props = defineProps<{ id: string }>()
const router = useRouter()
const { permissions, session } = usePortalAuth()
const { request, online, refresh } = useScopedRpc(() => permissions.value.includes('organisations.manage'))
const canPlan = computed(
  () => permissions.value.includes('courses.manage') && permissions.value.includes('jobs.manage'),
)
const { value: item, state } = useScopedRead(request, () => props.id, fetchEnquiry, 30_000, {
  cacheKey: 'enquiry-detail:item',
})
const { value: directory, state: contextState } = useScopedRead(request, () => props.id, fetchDirectory, 0, {
  cacheKey: 'enquiry-detail:directory',
})
const editing = shallowRef<Enquiry>()
const form = ref<Decision>()
const busy = ref(false)
const failure = ref<ReturnType<typeof commandFailure>>()
const notice = ref('')
const copiedSummary = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
let key = requestKey()
const actorId = computed(() => session.value?.user.id ?? '')
const canAssignSelf = computed(
  () =>
    !!actorId.value &&
    !!item.value &&
    !!directory.value?.staff.some((person) => person.id === actorId.value) &&
    item.value.responsible_id !== actorId.value,
)
onScopeDispose(() => clearTimeout(copyTimer))
watch(
  [request, () => props.id],
  () => {
    key = requestKey()
    form.value = editing.value = failure.value = undefined
    busy.value = false
    notice.value = ''
    copiedSummary.value = false
  },
  { flush: 'sync' },
)
function open(row: Enquiry, action: Decision['action'], presetNote = '') {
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
  form.value = { action, note: presetNote, value: value ?? '' }
  notice.value = ''
  failure.value = undefined
}
function closeEditor() {
  editing.value = undefined
  form.value = undefined
  failure.value = undefined
}
async function assignSelf() {
  const rpc = request.value
  const row = item.value
  const options = directory.value
  const uid = actorId.value
  if (!rpc || !row || !options || !uid || !canAssignSelf.value || busy.value) return
  const input: Decision = { action: 'assign', value: uid, note: '' }
  busy.value = true
  notice.value = ''
  failure.value = undefined
  try {
    await decideEnquiry(rpc, row, options, canPlan.value, input, key([row.id, row.version, input]))
    if (rpc !== request.value) return
    closeEditor()
    invalidateDomainQueries('enquiries:inbox')
    item.value = undefined
    refresh()
    notice.value = 'Anfrage dir zugewiesen.'
  } catch (error) {
    if (rpc !== request.value) return
    failure.value = commandFailure(error)
    if (failure.value.key === 'denied') refresh()
  } finally {
    if (rpc === request.value) busy.value = false
  }
}
async function copySummary() {
  const row = item.value
  if (!row || typeof window === 'undefined' || !navigator.clipboard?.writeText) return
  const p = row.payload
  const deliveryLabels = { online: 'Online', onsite: 'Vor Ort', flexible: 'Flexibel' }
  const link = new URL('/enquiries/' + row.id, window.location.origin).toString()
  const lines = [
    `Anfrage: ${p.topic}`,
    `Unternehmen: ${p.company_name}`,
    `Status: ${statuses[row.status]}`,
    `Eingegangen: ${shortInstant(row.received_at)}`,
    `Kontakt: ${p.contact_name}`,
    `E-Mail: ${p.email}`,
    ...(p.phone ? [`Telefon: ${p.phone}`] : []),
    `Zeitraum: ${p.preferred_dates || 'Offen'} · Umfang: ${p.duration || 'Offen'}`,
    `Durchführung: ${deliveryLabels[p.delivery_type]} · ${p.time_zone}`,
    '',
    p.message,
    '',
    link,
  ]
  try {
    await navigator.clipboard.writeText(lines.join('\n'))
    copiedSummary.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copiedSummary.value = false
    }, 2000)
  } catch {
    /* Clipboard access may be denied in restricted browser contexts. */
  }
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
    closeEditor()
    invalidateDomainQueries('enquiries:inbox')
    if (path) await router.push(path)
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
  <div class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      eyebrow="Kundenanfragen"
      :title="item?.payload.topic ?? 'Anfragedetails'"
      :description="item?.payload.company_name"
    >
      <template #actions>
        <UButton
          v-if="item"
          color="neutral"
          variant="outline"
          :icon="copiedSummary ? 'i-lucide-check' : 'i-lucide-copy'"
          class="rounded-full"
          @click="copySummary"
        >
          {{ copiedSummary ? 'Zusammenfassung kopiert' : 'Zusammenfassung kopieren' }}
        </UButton>
        <UButton
          to="/enquiries"
          color="neutral"
          variant="outline"
          icon="i-lucide-arrow-left"
          class="rounded-full"
        >
          Alle Anfragen
        </UButton>
      </template>
    </PageHeader>
    <UAlert v-if="notice" color="success" variant="soft" role="status" :description="notice" />
    <UAlert
      v-if="failure && !editing"
      color="error"
      variant="soft"
      role="alert"
      :description="failure.text"
    />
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
        <UCard
          :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl xl:sticky xl:top-20']"
          :ui="{ body: 'grid gap-2' }"
        >
          <h3 class="mb-1 font-display text-lg font-bold tracking-tight">Anfrage bearbeiten</h3>
          <UButton
            v-if="canAssignSelf"
            color="primary"
            variant="soft"
            icon="i-lucide-user-check"
            class="rounded-full"
            :disabled="busy"
            @click="assignSelf"
          >
            Mir zuweisen
          </UButton>
          <UButton
            v-for="action in permittedActions(item, directory, canPlan)"
            :key="action"
            :color="action === 'convert' ? 'primary' : 'neutral'"
            :variant="action === 'convert' ? 'solid' : 'outline'"
            :class="[
              'rounded-full',
              action === 'convert' &&
                'btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110',
            ]"
            :disabled="busy"
            @click="open(item, action)"
            >{{ choices[action] }}</UButton
          >
          <div class="mt-2 grid gap-1.5 border-t border-hairline/70 pt-3">
            <span class="text-xs font-medium text-muted">Notiz-Vorlagen</span>
            <div class="flex flex-wrap gap-1.5">
              <UButton
                v-for="preset in cannedNotes"
                :key="preset"
                type="button"
                size="sm"
                color="neutral"
                variant="ghost"
                class="h-auto justify-start rounded-full px-2.5 py-1 text-left text-xs whitespace-normal"
                :disabled="busy"
                @click="open(item, 'note', preset)"
              >
                {{ preset }}
              </UButton>
            </div>
          </div>
        </UCard>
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
        @close="closeEditor"
        @reload="refresh"
        @submit="submit"
      />
    </template>
  </div>
</template>
