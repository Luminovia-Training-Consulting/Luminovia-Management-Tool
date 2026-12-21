<script setup lang="ts">
import { ref } from "vue";
import { useCourseQuery } from "~/composables/useCourseQuery";
import type { CourseWorkspace } from "~/lib/course-workspace";
import {
  readAssignments,
  writeAssignment,
  type Change,
} from "~/lib/course-assignments";
import { courseTime } from "~/lib/course-library";
import CourseAssignmentEditor from "~/components/organisms/CourseAssignmentEditor.vue";
import AssignmentGroups from "~/components/organisms/AssignmentGroups.vue";
import AssignmentAttempt from "~/components/organisms/AssignmentAttempt.vue";
import CourseFeedback from "~/components/molecules/CourseFeedback.vue";
import AsyncState from "~/components/molecules/AsyncState.vue";
import Button from "~/components/ui/Button.vue";

const props = defineProps<{ room: CourseWorkspace; zone: string }>();
const open = ref(false);
const selected = ref("");
const offset = ref(0);
const editing = ref(false);
const { value, status, reload, busy, notice, warning, save } = useCourseQuery(
  () => (open.value ? (selected.value || "list") + ":" + offset.value : ""),
  (ctx) => readAssignments(ctx, props.room, selected.value, offset.value),
);
function select(id: string) {
  editing.value = false;
  selected.value = id;
  offset.value = 0;
}
async function change(action: Change) {
  let saved: string | undefined;
  await save(async (ctx, view) => {
    saved = await writeAssignment(ctx, props.room, view, action);
  }, "Kursaufgabe gespeichert.");
  if (saved && action.action === "save") {
    editing.value = false;
    selected.value = saved;
  }
}
function toggle() {
  open.value = !open.value;
  if (!open.value) {
    selected.value = "";
    offset.value = 0;
    editing.value = false;
  }
}
</script>

<template>
  <section class="grid min-w-0 gap-3 border-t pt-4 wrap-anywhere">
    <h3 class="font-semibold">Kursaufgaben</h3>
    <Button
      variant="outline"
      :aria-expanded="open"
      :disabled="busy"
      @click="toggle"
    >
      {{ open ? "Aufgaben schließen" : "Aufgaben öffnen" }}
    </Button>
    <template v-if="open">
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" @retry="reload" />
      <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-3">
        <template v-if="!selected && !editing">
          <Button
            v-if="value.can_manage && room.writable"
            @click="editing = true"
          >
            Aufgabe anlegen
          </Button>
          <p v-if="!value.assignments.length" class="text-muted-foreground">
            Keine Aufgaben vorhanden.
          </p>
          <ul class="grid gap-2">
            <li v-for="task in value.assignments" :key="task.id">
              <Button
                variant="outline"
                class="w-full justify-between"
                @click="select(task.id)"
              >
                <span>{{ task.title }}</span>
                <span class="text-xs">{{ courseTime(task.due_at, zone) }}</span>
              </Button>
            </li>
          </ul>
        </template>
        <template v-else>
          <Button
            v-if="!editing"
            variant="ghost"
            class="justify-self-start"
            @click="select('')"
          >
            Zur Aufgabenliste
          </Button>
          <CourseAssignmentEditor
            v-if="editing"
            :task="value.detail ?? undefined"
            :zone="zone"
            :disabled="busy || !!warning"
            @change="change"
            @cancel="editing = false"
          />
          <template v-else-if="value.detail">
            <h4 class="font-semibold">{{ value.detail.title }}</h4>
            <p class="whitespace-pre-wrap">{{ value.detail.instructions }}</p>
            <p>
              Abgabe bis {{ courseTime(value.detail.effective_due_at, zone) }}
            </p>
            <p
              v-if="!value.detail.published_version"
              class="text-muted-foreground"
            >
              Entwurf
            </p>
            <div
              v-if="value.can_manage && room.writable"
              class="flex flex-wrap gap-2"
            >
              <Button variant="outline" @click="editing = true"
                >Bearbeiten</Button
              >
              <Button
                v-if="value.detail.version !== value.detail.published_version"
                @click="change({ action: 'publish' })"
                >Veröffentlichen</Button
              >
            </div>
            <AssignmentGroups
              v-if="room.roster && room.writable"
              :task="value.detail"
              :zone="zone"
              :roster="room.roster"
              :staff="room.access.staff && value.can_manage"
              :disabled="busy || !!warning || !value.can_manage"
              @change="change"
            />
            <details class="rounded-lg border p-3">
              <summary class="cursor-pointer font-medium">
                Bewertungskriterien
              </summary>
              <ul class="mt-2 grid gap-2">
                <li
                  v-for="criterion in value.detail.rubric"
                  :key="criterion.label"
                >
                  <strong>{{ criterion.label }}</strong>
                  <span class="text-muted-foreground">
                    ·
                    {{
                      criterion.levels
                        .map((level) => level.label + " (" + level.points + ")")
                        .join(", ")
                    }}
                  </span>
                </li>
              </ul>
            </details>
            <AssignmentAttempt
              v-for="attempt in value.detail.attempts"
              :key="attempt.id"
              :row="attempt"
              :zone="zone"
              :review="value.can_manage && room.access.staff && room.writable"
              :disabled="busy || !!warning"
              @change="change"
            />
            <nav
              v-if="offset || value.detail.attempts.length === 25"
              aria-label="Abgabeseiten"
              class="flex flex-wrap items-center gap-2"
            >
              <Button
                variant="outline"
                :disabled="!offset"
                @click="offset -= 25"
                >Zurück</Button
              >
              <span>Seite {{ offset / 25 + 1 }}</span>
              <Button
                variant="outline"
                :disabled="value.detail.attempts.length < 25"
                @click="offset += 25"
                >Weiter</Button
              >
            </nav>
          </template>
        </template>
      </fieldset>
    </template>
  </section>
</template>
