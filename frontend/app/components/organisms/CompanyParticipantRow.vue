<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { BookPlus, Check, Copy, GraduationCap, Hash, Trash2, UserRoundCog } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import type { AssignableCourse, ManagedParticipant, ParticipantClassOption } from '~/lib/company-participants'
import { formatDateDe, getDateTimeFormatter } from '~/lib/format-cache'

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
          <Badge variant="outline" class="tabular-nums">{{ participant.luminovia_user_id }}</Badge>
          <Button
            v-if="participant.luminovia_user_id"
            type="button"
            size="icon-sm"
            variant="ghost"
            shape="pill"
            aria-label="Benutzer-ID kopieren"
            @click="copyUserId"
          >
            <Check v-if="copiedId" class="size-3.5" aria-hidden="true" />
            <Copy v-else class="size-3.5" aria-hidden="true" />
          </Button>
          <Badge v-if="participant.class_name" variant="secondary">
            <GraduationCap class="size-3.5" aria-hidden="true" />
            {{ participant.class_name }}
          </Badge>
          <Badge v-if="participant.company_reference" variant="info">
            <Hash class="size-3.5" aria-hidden="true" />
            {{ participant.company_reference }}
          </Badge>
          <span class="text-xs text-muted-foreground">Beitritt am {{ joinedLabel }}</span>
        </div>
      </div>
      <Button
        size="sm"
        variant="outline"
        class="justify-self-start"
        :aria-expanded="expanded"
        :disabled="busy"
        @click="expanded = !expanded"
      >
        <UserRoundCog class="size-4" aria-hidden="true" />
        {{ expanded ? 'Schließen' : 'Verwalten' }}
      </Button>
    </div>

    <div v-if="expanded" class="grid min-w-0 gap-4 rounded-lg border border-hairline bg-surface-muted/30 p-3">
      <div class="grid gap-3 md:grid-cols-2">
        <form class="grid gap-2" @submit.prevent="emit('setClass', classChoice || null)">
          <label class="grid gap-1 text-sm">
            <span class="font-medium">Klasse zuordnen</span>
            <Select v-model="classChoice" :disabled="busy">
              <option value="">Keine Klasse</option>
              <option v-for="option in classes" :key="option.id" :value="option.id">
                {{ option.name }}
              </option>
            </Select>
          </label>
          <div class="flex flex-wrap gap-2">
            <Button type="submit" size="sm" variant="outline" :disabled="busy || !classChanged">
              <Check class="size-4" aria-hidden="true" />
              Klasse speichern
            </Button>
          </div>
        </form>

        <form class="grid gap-2" @submit.prevent="emit('setReference', referenceInput.trim() || null)">
          <label class="grid gap-1 text-sm">
            <span class="font-medium">Interne Referenz</span>
            <Input
              v-model="referenceInput"
              maxlength="64"
              placeholder="z. B. Personalnummer oder Kostenstelle"
              :disabled="busy"
            />
          </label>
          <div class="flex flex-wrap gap-2">
            <Button type="submit" size="sm" variant="outline" :disabled="busy || !referenceChanged">
              Referenz speichern
            </Button>
            <Button
              v-if="participant.company_reference"
              size="sm"
              variant="ghost"
              :disabled="busy"
              @click="emit('setReference', null)"
            >
              Referenz löschen
            </Button>
          </div>
        </form>
      </div>

      <div v-if="lmsEnabled" class="grid gap-2">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <strong class="font-medium">In Kurse einschreiben</strong>
          <Button
            size="sm"
            variant="outline"
            :disabled="busy || coursesLoading"
            @click="emit('loadCourses', courseSearch, false)"
          >
            <BookPlus class="size-4" aria-hidden="true" />
            {{ courses ? 'Kurse aktualisieren' : 'Verfügbare Kurse laden' }}
          </Button>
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
            <Button type="submit" size="sm" variant="outline" :disabled="busy || coursesLoading">
              Suchen
            </Button>
          </form>
          <p v-if="!courses.length" class="text-xs text-muted-foreground">
            Keine weiteren verfügbaren Kurse gefunden.
          </p>
          <ul v-else class="divide-y rounded-lg border border-hairline bg-card px-3">
            <li v-for="course in courses" :key="course.run_id" class="flex items-start gap-2 py-2">
              <Checkbox
                :model-value="selectedRuns.includes(course.run_id)"
                :disabled="busy"
                @update:model-value="toggleCourse(course.run_id, Boolean($event))"
              >
                <span class="grid gap-0.5 text-sm wrap-anywhere">
                  <span class="font-medium">{{ course.title }}</span>
                  <span v-if="course.starts_at" class="text-xs text-muted-foreground">
                    {{ formatStart(course.starts_at, course.time_zone) }} · {{ course.time_zone }}
                  </span>
                </span>
              </Checkbox>
            </li>
          </ul>
          <InfiniteSentinel
            v-if="coursesHasMore && !busy && !coursesLoading"
            @visible="emit('loadCourses', courseSearch, true)"
          />
          <div v-if="courses.length" class="flex flex-wrap gap-2">
            <Button size="sm" :disabled="busy || !selectedRuns.length" @click="submitCourses">
              Ausgewählte Kurse zuweisen ({{ selectedRuns.length }})
            </Button>
          </div>
        </template>
      </div>

      <div class="flex flex-wrap items-center gap-2 pt-1">
        <template v-if="confirmingRemove">
          <span class="text-xs text-muted-foreground">
            Verknüpfung mit {{ participant.display_name }} wirklich aufheben?
          </span>
          <Button size="sm" variant="destructive" :disabled="busy" @click="emit('remove')">
            Entfernen bestätigen
          </Button>
          <Button size="sm" variant="ghost" :disabled="busy" @click="confirmingRemove = false">
            Abbrechen
          </Button>
        </template>
        <Button
          v-else
          size="sm"
          variant="ghost"
          class="text-danger"
          :disabled="busy"
          @click="confirmingRemove = true"
        >
          <Trash2 class="size-4" aria-hidden="true" />
          Aus Unternehmen entfernen
        </Button>
      </div>
    </div>
  </div>
</template>
