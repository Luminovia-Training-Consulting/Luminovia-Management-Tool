<script setup lang="ts">
import { ref, watch } from 'vue'
import {
  readPresets,
  presetVenues,
  presetForm,
  presetRequest,
  writePreset,
  type Preset,
} from '~/lib/course-presets'
import type { CompanyContact } from '~/lib/company-directory'
import { modes, platforms, locationLabel } from '~/lib/course-delivery'
import { useCourseQuery } from '~/composables/useCourseQuery'
import Dialog from '~/components/ui/Dialog.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ company: string; contacts: readonly CompanyContact[] }>()
const open = ref(false)
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => (open.value ? props.company : ''),
  async (ctx) => {
    const [presets, venues] = await Promise.all([
      readPresets(ctx, props.company),
      presetVenues(ctx, props.company),
    ])
    return { presets, venues }
  },
  { cacheKey: 'course:presets-editor' },
)
const edit = ref<Preset | null>()
const form = ref(presetForm())
const invalid = ref(false)
const archive = ref(false)
watch(value, () => {
  edit.value = undefined
  invalid.value = archive.value = false
})
function start(row?: Preset) {
  edit.value = row ?? null
  form.value = presetForm(row)
  invalid.value = archive.value = false
}
async function submit() {
  const row = edit.value ?? undefined
  if (!value.value || busy.value || warning.value || edit.value === undefined) return
  let payload
  try {
    if (
      !archive.value &&
      ((form.value.contact && !props.contacts.some((c) => c.id === form.value.contact && !c.archived_at)) ||
        (form.value.mode &&
          form.value.venue &&
          !value.value.venues.some((v) => v.id === form.value.venue && !v.archived_at)))
    )
      throw new Error('unavailable')
    payload =
      archive.value && row
        ? { name: row.name, config: row.config, archived: true }
        : presetRequest(form.value)
  } catch {
    invalid.value = true
    return
  }
  invalid.value = false
  await save(
    (ctx) => writePreset(ctx, props.company, row, payload),
    archive.value ? 'Vorgabe archiviert.' : 'Vorgabe gespeichert.',
  )
}
</script>
<template>
  <Button variant="outline" @click="open = true">Firmenvorgaben für Kurse</Button>
  <Dialog
    v-if="open"
    :open="open"
    title="Firmenvorgaben"
    description="Vorgaben lassen sich bei der Kursplanung übernehmen. Bereits geplante Kurse behalten ihre Einstellungen."
    class="max-h-[92dvh] w-[min(46rem,calc(100%-2rem))]"
    @update:open="open = $event"
  >
    <div class="grid gap-3 text-sm">
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" @retry="reload" />
      <template v-else-if="edit === undefined">
        <Button @click="start()">Vorgabe anlegen</Button>
        <p v-if="!value.presets.length">Keine aktiven Vorgaben.</p>
        <article v-for="row in value.presets" :key="row.id" class="grid gap-2 rounded-lg border p-3">
          <h3 class="font-semibold wrap-anywhere">{{ row.name }}</h3>
          <p>
            {{
              [
                row.config.time_zone,
                row.config.delivery && modes[row.config.delivery.mode],
                row.config.starts_at && row.config.starts_at + ' – ' + row.config.ends_at,
              ]
                .filter(Boolean)
                .join(' · ')
            }}
          </p>
          <Button variant="outline" @click="start(row)">Bearbeiten</Button>
        </article></template
      >
      <form v-else @submit.prevent="submit">
        <fieldset :disabled="busy || !!warning" class="grid min-w-0 gap-3">
          <p v-if="archive">„{{ edit?.name }}“ für neue Durchführungen archivieren?</p>
          <template v-else>
            <label>Name<Input v-model="form.name" required maxlength="120" /></label>
            <label>Zeitzone<Input v-model="form.zone" placeholder="Europe/Berlin" /></label>
            <div class="grid grid-cols-2 gap-2">
              <label>Beginn<Input type="time" v-model="form.start" /></label
              ><label>Ende<Input type="time" v-model="form.end" /></label>
            </div>
            <label
              >Kontakt<Select v-model="form.contact"
                ><option value="">Kein Kontakt</option>
                <option
                  v-if="form.contact && !contacts.some((c) => c.id === form.contact)"
                  :value="form.contact"
                  disabled
                >
                  Kontakt nicht geladen
                </option>
                <option v-for="row in contacts" :key="row.id" :disabled="!!row.archived_at" :value="row.id">
                  {{ row.name || row.email || 'Kontakt' }}
                </option></Select
              ></label
            >
            <label
              >Format<Select v-model="form.mode"
                ><option value="">Keine Vorgabe</option>
                <option v-for="(label, id) in modes" :key="id" :value="id">{{ label }}</option></Select
              ></label
            >
            <template v-if="form.mode">
              <label
                >Standort<Select v-model="form.venue"
                  ><option value="">Kein Standort</option>
                  <option
                    v-for="row in value.venues"
                    :key="row.id"
                    :value="row.id"
                    :disabled="!!row.archived_at"
                  >
                    {{ locationLabel(row.details) }}
                  </option></Select
                ></label
              >
              <label
                >Plattform<Select v-model="form.platform"
                  ><option value="">Keine Plattform</option>
                  <option
                    v-for="(label, id) in { ...platforms, company: 'Firmenplattform' }"
                    :key="id"
                    :value="id"
                  >
                    {{ label }}
                  </option></Select
                ></label
              >
              <label>Hinweise für Lehrkräfte<Textarea v-model="form.instructions" maxlength="2000" /></label>
            </template>
            <p v-if="invalid" class="text-danger" role="alert">
              Bitte Zeitzone, beide Uhrzeiten und verfügbare Kontakte und Standorte prüfen.
            </p>
          </template>
          <Button type="submit" :variant="archive ? 'destructive' : 'default'">{{
            archive ? 'Archivierung bestätigen' : 'Vorgabe speichern'
          }}</Button>
          <Button v-if="edit && !archive" variant="outline" @click="archive = true"
            >Vorgabe archivieren</Button
          >
          <Button variant="ghost" @click="edit = undefined">Abbrechen</Button>
        </fieldset>
      </form>
    </div>
  </Dialog>
</template>
