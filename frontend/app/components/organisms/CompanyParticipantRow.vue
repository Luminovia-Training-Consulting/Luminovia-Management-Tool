<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import type { AssignableCourse, ManagedParticipant, ParticipantClassOption } from '~/lib/company-participants'
import { formatDateDe, getDateTimeFormatter } from '~/lib/format-cache'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  participant: ManagedParticipant
  classes: readonly ParticipantClassOption[]
  busy: boolean
  lmsEnabled: boolean
  courses?: readonly AssignableCourse[]
  coursesLoading: boolean
  coursesHasMore: boolean
}>()

const emit = defineEmits<{
  setClass: [classId: string | null]
  setReference: [reference: string | null]
  loadCourses: [search: string, append: boolean]
  assignCourses: [runIds: string[]]
  remove: []
}>()

const expanded = ref(false)
const confirmingRemove = ref(false)
const classChoice = ref(props.participant.class_id ?? '')
const referenceInput = ref(props.participant.company_reference ?? '')
const courseSearch = ref('')
const selectedRuns = shallowRef<string[]>([])
const copiedId = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

async function copyUserId() {
  const value = props.participant.luminovia_user_id
  if (!value) return
  try {
    await navigator.clipboard.writeText(value)
    copiedId.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copiedId.value = false
    }, 2000)
  } catch {
    copiedId.value = false
  }
}

watch(
  () => [props.participant.class_id, props.participant.company_reference, props.participant.version],
  () => {
    classChoice.value = props.participant.class_id ?? ''
    referenceInput.value = props.participant.company_reference ?? ''
    confirmingRemove.value = false
  },
)

const joinedLabel = computed(() => formatDateDe(props.participant.joined_at))

const classChanged = computed(() => (classChoice.value || null) !== props.participant.class_id)
const referenceChanged = computed(
  () => (referenceInput.value.trim() || null) !== props.participant.company_reference,
)
const classItems = computed<PortalSelectItem[]>(() => [
  selectItem('Keine Klasse', ''),
  ...props.classes.map((option) => selectItem(option.name, option.id)),
])

function toggleCourse(runId: string, checked: boolean) {
  if (checked) {
    if (!selectedRuns.value.includes(runId)) selectedRuns.value = [...selectedRuns.value, runId]
  } else {
    selectedRuns.value = selectedRuns.value.filter((item) => item !== runId)
  }
}

function submitCourses() {
  if (!selectedRuns.value.length) return
  emit('assignCourses', [...selectedRuns.value])
  selectedRuns.value = []
}

function formatStart(value: string | null, timeZone: string) {
  if (!value) return ''
  try {
    return getDateTimeFormatter('de-DE', {
      dateStyle: 'medium',
      timeStyle: 'short',
      timeZone,
    }).format(new Date(value))
  } catch {
    return formatDateDe(value)
  }
}
</script>

<template>
  <div class="list-row-virtual grid min-w-0 gap-3 py-3 text-sm">
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div class="grid min-w-0 gap-1.5 wrap-anywhere">
        <strong class="font-semibold">{{ participant.display_name }}</strong>
        <div class="flex flex-wrap items-center gap-1.5">
          <UBadge color="neutral" variant="outline" class="tabular-nums">{{
            participant.luminovia_user_id
          }}</UBadge>
          <UButton
            v-if="participant.luminovia_user_id"
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            :icon="copiedId ? 'i-lucide-check' : 'i-lucide-copy'"
            class="size-9 min-h-9 rounded-full"
            aria-label="Benutzer-ID kopieren"
            @click="copyUserId"
          />
          <UBadge v-if="participant.class_name" color="neutral" variant="soft" icon="i-lucide-graduation-cap">
            {{ participant.class_name }}
          </UBadge>
          <UBadge v-if="participant.company_reference" color="info" variant="subtle" icon="i-lucide-hash">
            {{ participant.company_reference }}
          </UBadge>
          <span class="text-xs text-muted-foreground">Beitritt am {{ joinedLabel }}</span>
        </div>
      </div>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-user-round-cog"
        class="justify-self-start"
        :aria-expanded="expanded"
        :disabled="busy"
        @click="expanded = !expanded"
      >
        {{ expanded ? 'Schließen' : 'Verwalten' }}
      </UButton>
    </div>

    <div v-if="expanded" class="grid min-w-0 gap-4 rounded-lg border border-hairline bg-surface-muted/30 p-3">
      <div class="grid gap-3 md:grid-cols-2">
        <form class="grid gap-2" @submit.prevent="emit('setClass', classChoice || null)">
          <label class="grid gap-1 text-sm">
            <span class="font-medium">Klasse zuordnen</span>
            <USelect
              :model-value="toSelectValue(classChoice)"
              :items="classItems"
              value-key="value"
              label-key="label"
              class="w-full"
              :disabled="busy"
              @update:model-value="classChoice = fromSelectValue($event)"
            />
          </label>
          <div class="flex flex-wrap gap-2">
            <UButton
              type="submit"
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-check"
              :disabled="busy || !classChanged"
            >
              Klasse speichern
            </UButton>
          </div>
        </form>

        <form class="grid gap-2" @submit.prevent="emit('setReference', referenceInput.trim() || null)">
          <label class="grid gap-1 text-sm">
            <span class="font-medium">Interne Referenz</span>
            <UInput
              v-model="referenceInput"
              class="w-full"
              maxlength="64"
              placeholder="z. B. Personalnummer oder Kostenstelle"
              :disabled="busy"
            />
          </label>
          <div class="flex flex-wrap gap-2">
            <UButton
              type="submit"
              size="sm"
              color="neutral"
              variant="outline"
              :disabled="busy || !referenceChanged"
            >
              Referenz speichern
            </UButton>
            <UButton
              v-if="participant.company_reference"
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              :disabled="busy"
              @click="emit('setReference', null)"
            >
              Referenz löschen
            </UButton>
          </div>
        </form>
      </div>

      <div v-if="lmsEnabled" class="grid gap-2">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <strong class="font-medium">In Kurse einschreiben</strong>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-book-plus"
            :disabled="busy || coursesLoading"
            @click="emit('loadCourses', courseSearch, false)"
          >
            {{ courses ? 'Kurse aktualisieren' : 'Verfügbare Kurse laden' }}
          </UButton>
        </div>
        <template v-if="courses">
          <form
            class="flex flex-wrap items-end gap-2"
            @submit.prevent="emit('loadCourses', courseSearch, false)"
          >
            <SearchField
              v-model="courseSearch"
              class="min-w-48 flex-1"
              label="Kurse suchen"
              placeholder="Kurstitel"
              :disabled="busy || coursesLoading"
            />
            <UButton
              type="submit"
              size="sm"
              color="neutral"
              variant="outline"
              :disabled="busy || coursesLoading"
            >
              Suchen
            </UButton>
          </form>
          <p v-if="!courses.length" class="text-xs text-muted-foreground">
            Keine weiteren verfügbaren Kurse gefunden.
          </p>
          <ul v-else class="divide-y rounded-lg border border-hairline bg-card px-3">
            <li v-for="course in courses" :key="course.run_id" class="flex items-start gap-2 py-2">
              <UCheckbox
                :model-value="selectedRuns.includes(course.run_id)"
                :disabled="busy"
                @update:model-value="toggleCourse(course.run_id, $event === true)"
              >
                <template #label>
                  <span class="grid gap-0.5 text-sm wrap-anywhere">
                    <span class="font-medium">{{ course.title }}</span>
                    <span v-if="course.starts_at" class="text-xs text-muted-foreground">
                      {{ formatStart(course.starts_at, course.time_zone) }} · {{ course.time_zone }}
                    </span>
                  </span>
                </template>
              </UCheckbox>
            </li>
          </ul>
          <InfiniteSentinel
            v-if="coursesHasMore && !busy && !coursesLoading"
            @visible="emit('loadCourses', courseSearch, true)"
          />
          <div v-if="courses.length" class="flex flex-wrap gap-2">
            <UButton size="sm" :disabled="busy || !selectedRuns.length" @click="submitCourses">
              Ausgewählte Kurse zuweisen ({{ selectedRuns.length }})
            </UButton>
          </div>
        </template>
      </div>

      <div class="flex flex-wrap items-center gap-2 pt-1">
        <template v-if="confirmingRemove">
          <span class="text-xs text-muted-foreground">
            Verknüpfung mit {{ participant.display_name }} wirklich aufheben?
          </span>
          <UButton size="sm" color="error" variant="solid" :disabled="busy" @click="emit('remove')">
            Entfernen bestätigen
          </UButton>
          <UButton
            size="sm"
            color="neutral"
            variant="ghost"
            :disabled="busy"
            @click="confirmingRemove = false"
          >
            Abbrechen
          </UButton>
        </template>
        <UButton
          v-else
          size="sm"
          color="error"
          variant="ghost"
          icon="i-lucide-trash-2"
          :disabled="busy"
          @click="confirmingRemove = true"
        >
          Aus Unternehmen entfernen
        </UButton>
      </div>
    </div>
  </div>
</template>
