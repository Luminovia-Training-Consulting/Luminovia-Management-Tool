<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, shallowRef } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
import {
  assignParticipantCourses,
  classifyParticipantError,
  readAssignableCourses,
  readManagedParticipants,
  readParticipantClasses,
  removeParticipant,
  requestParticipantLink,
  setParticipantClass,
  setParticipantReference,
  type AssignableCourse,
  type ManagedParticipant,
  type ParticipantClassOption,
} from '~/lib/company-participants'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CompanyParticipantInviteForm from '~/components/molecules/CompanyParticipantInviteForm.vue'
import CompanyParticipantRow from '~/components/organisms/CompanyParticipantRow.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'

type CourseBucket = {
  items: AssignableCourse[]
  hasMore: boolean
  loading: boolean
  search: string
}

const props = withDefaults(
  defineProps<{ ctx: CompanyContext; company: ActiveCompany; autoLoad?: boolean; embedded?: boolean }>(),
  { autoLoad: false, embedded: false },
)

const { capabilities } = useInstallation()
const lmsEnabled = computed(() => Boolean(capabilities.value?.lms))
const rows = shallowRef<ManagedParticipant[]>()
const classes = shallowRef<ParticipantClassOption[]>([])
const courseBuckets = ref<Record<string, CourseBucket>>({})
const open = ref(false)
const failed = ref<'unavailable' | 'denied'>()
const search = ref('')
const limit = ref(25)
const busy = ref(false)
const notice = ref('')
const actionError = ref('')

const visible = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return (rows.value ?? []).filter(
    (row) =>
      !term ||
      [row.display_name, row.luminovia_user_id, row.company_reference, row.class_name].some((value) =>
        value?.toLocaleLowerCase('de').includes(term),
      ),
  )
})

let controller: AbortController | undefined
function getSignal() {
  controller?.abort()
  controller = new AbortController()
  return AbortSignal.any([controller.signal, props.ctx.signal])
}
function close() {
  controller?.abort()
  open.value = false
  rows.value = undefined
  classes.value = []
  courseBuckets.value = {}
  search.value = ''
  notice.value = ''
  actionError.value = ''
  limit.value = 25
}
onScopeDispose(() => controller?.abort())

function errorText(kind: ReturnType<typeof classifyParticipantError>) {
  if (kind === 'denied') return 'Keine Berechtigung für diese Aktion.'
  if (kind === 'conflict') return 'Der Eintrag wurde inzwischen geändert. Bitte aktualisiere die Liste.'
  if (kind === 'invalid') return 'Bitte überprüfe die Eingaben.'
  return 'Aktion konnte nicht bestätigt werden. Bitte den aktuellen Stand erneut laden.'
}

async function load(keepFeedback = false) {
  const signal = getSignal()
  open.value = true
  failed.value = undefined
  if (!keepFeedback) {
    notice.value = ''
    actionError.value = ''
  }
  try {
    const [result, classOptions] = await Promise.all([
      readManagedParticipants({ ...props.ctx, signal }, props.company),
      readParticipantClasses({ ...props.ctx, signal }, props.company).catch(() => []),
    ])
    if (signal.aborted) return
    rows.value = result
    classes.value = classOptions
  } catch (error) {
    if (!signal.aborted) {
      const kind = classifyParticipantError(error)
      failed.value = kind === 'denied' ? 'denied' : 'unavailable'
    }
  }
}

async function mutate(action: (signal: AbortSignal) => Promise<string>) {
  if (busy.value) return
  busy.value = true
  notice.value = ''
  actionError.value = ''
  const signal = getSignal()
  try {
    const message = await action(signal)
    if (signal.aborted) return
    notice.value = message
    await load(true)
  } catch (error) {
    if (signal.aborted) return
    const kind = classifyParticipantError(error)
    actionError.value = errorText(kind)
    if (kind === 'conflict') await load(true)
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

function invite(code: string) {
  void mutate(async (signal) => {
    await requestParticipantLink({ ...props.ctx, signal }, props.company, code)
    return 'Einladung wurde übermittelt.'
  })
}

function updateClass(person: ManagedParticipant, classId: string | null) {
  void mutate(async (signal) => {
    await setParticipantClass({ ...props.ctx, signal }, props.company, person, classId)
    return 'Klassenzuordnung gespeichert.'
  })
}

function updateReference(person: ManagedParticipant, reference: string | null) {
  void mutate(async (signal) => {
    await setParticipantReference({ ...props.ctx, signal }, props.company, person, reference)
    return reference ? 'Interne Referenz gespeichert.' : 'Interne Referenz entfernt.'
  })
}

async function loadCourses(userId: string, query: string, append: boolean) {
  const current = courseBuckets.value[userId]
  const offset = append && current ? current.items.length : 0
  courseBuckets.value = {
    ...courseBuckets.value,
    [userId]: {
      items: append && current ? current.items : [],
      hasMore: false,
      loading: true,
      search: query,
    },
  }
  actionError.value = ''
  const signal = AbortSignal.any([controller?.signal ?? new AbortController().signal, props.ctx.signal])
  try {
    const page = await readAssignableCourses({ ...props.ctx, signal }, props.company, userId, query, offset)
    if (signal.aborted) return
    courseBuckets.value = {
      ...courseBuckets.value,
      [userId]: {
        items: append && current ? [...current.items, ...page.items] : page.items,
        hasMore: page.has_more,
        loading: false,
        search: query,
      },
    }
  } catch (error) {
    if (signal.aborted) return
    actionError.value = errorText(classifyParticipantError(error))
    courseBuckets.value = {
      ...courseBuckets.value,
      [userId]: {
        items: append && current ? current.items : [],
        hasMore: false,
        loading: false,
        search: query,
      },
    }
  }
}

function assignCourses(person: ManagedParticipant, runIds: string[]) {
  void mutate(async (signal) => {
    const result = await assignParticipantCourses(
      { ...props.ctx, signal },
      props.company,
      person.user_id,
      runIds,
    )
    const next = { ...courseBuckets.value }
    delete next[person.user_id]
    courseBuckets.value = next
    return result.enrolled.length
      ? `${result.enrolled.length} Kurs(e) zugewiesen.`
      : 'Alle ausgewählten Kurse waren bereits zugewiesen.'
  })
}

function removePerson(person: ManagedParticipant) {
  void mutate(async (signal) => {
    await removeParticipant({ ...props.ctx, signal }, props.company, person)
    return `${person.display_name} wurde aus dem Unternehmen entfernt.`
  })
}

onMounted(() => {
  if (props.autoLoad) void load()
})
</script>

<template>
  <section class="grid min-w-0 gap-4 text-sm" :class="embedded ? '' : 'border-t border-hairline pt-4'">
    <div class="flex flex-wrap items-center gap-2">
      <Button
        v-if="!autoLoad"
        variant="outline"
        class="justify-self-start"
        :aria-expanded="open"
        @click="open ? close() : load()"
      >
        {{ open ? 'Teilnehmende ausblenden' : 'Teilnehmende anzeigen' }}
      </Button>
      <Button
        v-else-if="open"
        variant="outline"
        size="sm"
        class="justify-self-start"
        :disabled="busy"
        @click="load()"
      >
        Liste aktualisieren
      </Button>
    </div>

    <template v-if="open">
      <AsyncState v-if="failed" :state="failed" @retry="load()" />
      <AsyncState v-else-if="!rows" state="loading" />
      <template v-else>
        <Alert v-if="notice" tone="success">{{ notice }}</Alert>
        <Alert v-if="actionError" tone="destructive">{{ actionError }}</Alert>

        <CompanyParticipantInviteForm :busy="busy" @invite="invite" />

        <SearchField
          v-model="search"
          label="Teilnehmende suchen"
          placeholder="Name, ID oder Klasse"
          @update:model-value="limit = 25"
        />
        <p role="status" class="text-xs text-muted-foreground">
          {{ visible.length }} von {{ rows.length }} Personen
        </p>

        <AsyncState
          v-if="!rows.length"
          state="empty"
          message="Noch keine Teilnehmenden mit diesem Unternehmen verknüpft."
        />
        <AsyncState
          v-else-if="!visible.length"
          state="empty"
          message="Keine passenden Teilnehmenden für diese Suche."
        />
        <ul v-else class="divide-y">
          <CompanyParticipantRow
            v-for="person in visible.slice(0, limit)"
            :key="person.user_id"
            :participant="person"
            :classes="classes"
            :busy="busy"
            :lms-enabled="lmsEnabled"
            :courses="courseBuckets[person.user_id]?.items"
            :courses-loading="Boolean(courseBuckets[person.user_id]?.loading)"
            :courses-has-more="Boolean(courseBuckets[person.user_id]?.hasMore)"
            @set-class="updateClass(person, $event)"
            @set-reference="updateReference(person, $event)"
            @load-courses="(q, append) => loadCourses(person.user_id, q, append)"
            @assign-courses="assignCourses(person, $event)"
            @remove="removePerson(person)"
          />
        </ul>
        <Button
          v-if="limit < visible.length"
          variant="outline"
          class="justify-self-start"
          @click="limit += 25"
        >
          Weitere Personen anzeigen
        </Button>
      </template>
    </template>
  </section>
</template>
