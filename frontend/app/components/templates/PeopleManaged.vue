<script setup lang="ts">
import { Plus, Save, X } from 'lucide-vue-next'
import { computed, onMounted, ref, shallowRef, useId } from 'vue'
import { z } from 'zod'
import { editProfileAllowed, managedProfile, type Managed } from '~/lib/managed-account'
import type { Person } from '~/lib/people-directory'
import type { PeopleContext } from '~/lib/people-details'
import { assertCurrent } from '~/lib/portal-setup'
import { accessDenied, scopedRpc } from '~/lib/scoped-rpc'
import { validZone } from '../../../shared/courses/dates'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Label from '~/components/ui/Label.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

type TagField = 'languages' | 'labels'
type EditorMode = 'full' | 'basic'

interface FormState {
  display_name: string
  locale: 'de' | 'en'
  time_zone: string
  phone: string
  country: string
  bio_de: string
  bio_en: string
  teaching_experience: string
  languages: string[]
  labels: string[]
}

const MAX_LANGUAGES = 15
const MAX_LANGUAGE_WIDTH = 50
const MAX_LABELS = 20
const MAX_LABEL_WIDTH = 40
const CONTROL_CHAR = /\p{Cc}/u

const managedDetailsSchema = z.object({
  id: z.uuid(),
  display_name: z.string().max(120),
  bio_de: z.string().nullable(),
  bio_en: z.string().nullable(),
  phone: z.string().nullable(),
  time_zone: z.string().max(128).refine(validZone),
  locale: z.enum(['de', 'en']),
  country: z.string().nullable(),
  teaching_experience: z.string().nullable(),
  languages: z.array(z.string()),
  labels: z.array(z.string()),
})

const { ctx, person, inDialog } = defineProps<{
  ctx: PeopleContext
  person: Person
  inDialog?: boolean
}>()
const emit = defineEmits<{ busy: [value: boolean]; saved: [message?: string]; cancel: [] }>()

const fieldId = useId()
const zones = Intl.supportedValuesOf('timeZone')
const mode = ref<EditorMode>('full')
const basicOriginal = shallowRef<Managed>()
const original = shallowRef<FormState>()
const draft = shallowRef<FormState>()
const languageInput = ref('')
const labelInput = ref('')
const busy = ref(false)
const failed = ref(false)
const errorMessage = ref('')
const noticeMessage = ref('')

const zoneOptions = computed(() => Array.from(new Set([draft.value?.time_zone ?? 'UTC', 'UTC', ...zones])))
const canSubmit = computed(() => !busy.value && Boolean(draft.value?.display_name.trim()))

function cloneForm(value: FormState): FormState {
  return {
    ...value,
    languages: [...value.languages],
    labels: [...value.labels],
  }
}

function formFromDetails(data: z.infer<typeof managedDetailsSchema>): FormState {
  return {
    display_name: data.display_name,
    locale: data.locale,
    time_zone: data.time_zone,
    phone: data.phone ?? '',
    country: data.country ?? '',
    bio_de: data.bio_de ?? '',
    bio_en: data.bio_en ?? '',
    teaching_experience: data.teaching_experience ?? '',
    languages: [...data.languages],
    labels: [...data.labels],
  }
}

function formFromBasic(data: Managed): FormState {
  return {
    display_name: data.display_name,
    locale: data.locale,
    time_zone: data.time_zone,
    phone: '',
    country: '',
    bio_de: '',
    bio_en: '',
    teaching_experience: '',
    languages: [],
    labels: [],
  }
}

function isMissingDetailsRpc(reason: unknown): boolean {
  if (reason instanceof z.ZodError) return true
  if (typeof reason === 'object' && reason !== null) {
    const code = 'code' in reason ? String(reason.code) : ''
    const status = 'status' in reason ? Number(reason.status) : 0
    if (['PGRST202', '42883', '404'].includes(code) || status === 404 || status === 501) return true
    const message = 'message' in reason && typeof reason.message === 'string' ? reason.message : ''
    if (message.includes('managed_profile_details') && /not found|unknown|does not exist/i.test(message)) {
      return true
    }
  }
  return false
}

function updateField<K extends keyof FormState>(key: K, value: FormState[K]) {
  if (!draft.value) return
  draft.value = { ...draft.value, [key]: value }
  errorMessage.value = ''
  noticeMessage.value = ''
}

function updateDisplayName(value: string | undefined) {
  updateField('display_name', value ?? '')
}

function updateLocale(value: string | undefined) {
  updateField('locale', value === 'en' ? 'en' : 'de')
}

function updateTimeZone(value: string | undefined) {
  updateField('time_zone', value ?? 'UTC')
}

function normalizeTagList(values: readonly string[], limit: number, maxWidth: number): string[] {
  const deduped = new Map<string, string>()
  for (const raw of values) {
    const cleaned = raw.trim()
    if (!cleaned) continue
    if (cleaned.length > maxWidth || CONTROL_CHAR.test(cleaned)) {
      throw new Error('invalid_tag')
    }
    const key = cleaned.toLowerCase()
    const current = deduped.get(key)
    if (!current || cleaned < current) deduped.set(key, cleaned)
  }
  if (deduped.size > limit) {
    throw new Error('too_many_tags')
  }
  return Array.from(deduped.values())
}

function appendTag(kind: TagField, rawInput: string): string | undefined {
  if (!draft.value) return undefined
  const limit = kind === 'languages' ? MAX_LANGUAGES : MAX_LABELS
  const maxWidth = kind === 'languages' ? MAX_LANGUAGE_WIDTH : MAX_LABEL_WIDTH
  const labelText = kind === 'languages' ? 'Unterrichtssprachen' : 'Stichwörter / Labels'
  const cleaned = rawInput.trim()
  if (!cleaned) return ''
  if (cleaned.length > maxWidth || CONTROL_CHAR.test(cleaned)) {
    return `${labelText}: Maximal ${maxWidth} Zeichen ohne Steuerzeichen.`
  }
  const existing = draft.value[kind]
  const lower = cleaned.toLowerCase()
  const exists = existing.some((item) => item.toLowerCase() === lower)
  if (!exists && existing.length >= limit) {
    return `${labelText}: Maximal ${limit} Einträge erlaubt.`
  }
  const next = normalizeTagList([...existing, cleaned], limit, maxWidth)
  draft.value = { ...draft.value, [kind]: next }
  if (kind === 'languages') languageInput.value = ''
  else labelInput.value = ''
  errorMessage.value = ''
  noticeMessage.value = ''
  return ''
}

function addTag(kind: TagField) {
  const raw = kind === 'languages' ? languageInput.value : labelInput.value
  const error = appendTag(kind, raw)
  if (error) errorMessage.value = error
}

function removeTag(kind: TagField, index: number) {
  if (!draft.value) return
  draft.value = {
    ...draft.value,
    [kind]: draft.value[kind].filter((_, idx) => idx !== index),
  }
  errorMessage.value = ''
  noticeMessage.value = ''
}

function optionalSingleLine(value: string, maxLen: number): string | null {
  if (value.length > maxLen || CONTROL_CHAR.test(value)) {
    throw new Error('invalid_field')
  }
  const trimmed = value.trim()
  return trimmed.length ? trimmed : null
}

function optionalMultiline(value: string, maxLen: number): string | null {
  if (value.length > maxLen || value.includes('\0')) {
    throw new Error('invalid_field')
  }
  return value.trim().length ? value : null
}

function buildPayload(current: FormState) {
  const displayName = current.display_name.trim()
  if (!displayName || displayName.length > 120 || CONTROL_CHAR.test(displayName)) {
    throw new Error('Bitte einen gültigen Anzeigenamen (1–120 Zeichen) angeben.')
  }
  if (!validZone(current.time_zone)) {
    throw new Error('Bitte eine gültige Zeitzone auswählen.')
  }
  const phone = optionalSingleLine(current.phone, 50)
  const country = optionalSingleLine(current.country, 100)
  const bioDe = optionalMultiline(current.bio_de, 4000)
  const bioEn = optionalMultiline(current.bio_en, 4000)
  if (current.teaching_experience.length > 4000 || current.teaching_experience.includes('\0')) {
    throw new Error('Unterrichtserfahrung darf maximal 4000 Zeichen enthalten.')
  }
  const languages = normalizeTagList(current.languages, MAX_LANGUAGES, MAX_LANGUAGE_WIDTH)
  const labels = normalizeTagList(current.labels, MAX_LABELS, MAX_LABEL_WIDTH)
  return {
    display_name: displayName,
    bio_de: bioDe,
    bio_en: bioEn,
    phone,
    time_zone: current.time_zone,
    locale: current.locale,
    country,
    teaching_experience: current.teaching_experience.length ? current.teaching_experience : null,
    languages,
    labels,
  }
}

async function load() {
  if (busy.value || ctx.signal.aborted) return
  if (!editProfileAllowed(ctx, person)) {
    failed.value = true
    return
  }
  busy.value = true
  emit('busy', true)
  failed.value = false
  errorMessage.value = ''
  noticeMessage.value = ''
  try {
    const userId = z.uuid().parse(person.id)
    try {
      const response = await scopedRpc(ctx, 'managed_profile_details', { p_user_id: userId })
      await assertCurrent(ctx.client, ctx.session)
      ctx.signal.throwIfAborted()
      const parsed = managedDetailsSchema.parse(response)
      if (parsed.id !== userId) throw new Error('person_mismatch')
      const state = formFromDetails(parsed)
      mode.value = 'full'
      basicOriginal.value = undefined
      original.value = state
      draft.value = cloneForm(state)
      languageInput.value = ''
      labelInput.value = ''
    } catch (reason) {
      if (ctx.signal.aborted) return
      if (accessDenied(reason) || !isMissingDetailsRpc(reason)) throw reason
      const fallback = await managedProfile(ctx, person)
      const state = formFromBasic(fallback)
      mode.value = 'basic'
      basicOriginal.value = fallback
      original.value = state
      draft.value = cloneForm(state)
      languageInput.value = ''
      labelInput.value = ''
    }
  } catch {
    if (!ctx.signal.aborted) failed.value = true
  } finally {
    busy.value = false
    emit('busy', false)
  }
}

async function save() {
  if (busy.value || ctx.signal.aborted || !original.value || !draft.value) return
  if (!editProfileAllowed(ctx, person)) {
    errorMessage.value = 'Keine Berechtigung zum Bearbeiten dieses Kontoprofils.'
    return
  }
  errorMessage.value = ''
  noticeMessage.value = ''
  if (mode.value === 'full') {
    const languageError = appendTag('languages', languageInput.value)
    if (languageError) {
      errorMessage.value = languageError
      return
    }
    const labelError = appendTag('labels', labelInput.value)
    if (labelError) {
      errorMessage.value = labelError
      return
    }
  }
  busy.value = true
  emit('busy', true)
  try {
    if (mode.value === 'basic' && basicOriginal.value) {
      const saved = await managedProfile(ctx, person, {
        original: basicOriginal.value,
        draft: {
          display_name: draft.value.display_name,
          locale: draft.value.locale,
          time_zone: draft.value.time_zone,
        },
      })
      const state = formFromBasic(saved)
      basicOriginal.value = saved
      original.value = state
      draft.value = cloneForm(state)
    } else {
      const userId = z.uuid().parse(person.id)
      const payload = buildPayload(draft.value)
      const response = await scopedRpc(ctx, 'save_managed_profile_details', {
        p_user_id: userId,
        p_payload: payload,
      })
      await assertCurrent(ctx.client, ctx.session)
      ctx.signal.throwIfAborted()
      const saved = managedDetailsSchema.parse(response)
      if (saved.id !== userId) throw new Error('person_mismatch')
      const state = formFromDetails(saved)
      original.value = state
      draft.value = cloneForm(state)
    }
    noticeMessage.value = 'Kontoprofil gespeichert.'
    emit('saved', noticeMessage.value)
  } catch (reason) {
    if (ctx.signal.aborted) return
    if (reason instanceof Error) {
      if (['invalid_field', 'invalid_tag', 'too_many_tags'].includes(reason.message)) {
        errorMessage.value =
          'Bitte prüfe die Eingaben (Telefon max. 50, Land max. 100, Texte max. 4000 Zeichen).'
      } else if (reason.message.startsWith('Bitte ') || reason.message.startsWith('Unterrichtserfahrung ')) {
        errorMessage.value = reason.message
      } else {
        errorMessage.value = 'Speichern nicht bestätigt. Bitte aktuellen Stand prüfen.'
      }
    } else {
      errorMessage.value = 'Speichern nicht bestätigt. Bitte aktuellen Stand prüfen.'
    }
  } finally {
    busy.value = false
    emit('busy', false)
  }
}

function resetDraft() {
  if (original.value) draft.value = cloneForm(original.value)
  languageInput.value = ''
  labelInput.value = ''
  errorMessage.value = ''
  noticeMessage.value = ''
}

function cancelEdit() {
  resetDraft()
  emit('cancel')
}

onMounted(() => void load())
</script>

<template>
  <component
    :is="inDialog ? 'div' : Card"
    v-bind="inDialog ? {} : { accent: 'mint' }"
    :class="inDialog ? 'grid min-w-0 gap-4' : 'm-4 grid min-w-0 gap-4 rounded-2xl p-4 sm:p-5'"
  >
    <h3 v-if="!inDialog" class="font-display font-semibold">Kontoprofil bearbeiten</h3>
    <AsyncState v-if="!draft || failed" :state="failed ? 'unavailable' : 'loading'" @retry="load()" />
    <form v-else class="grid min-w-0 gap-4" :aria-busy="busy" @submit.prevent="save">
      <div class="grid min-w-0 gap-4 sm:grid-cols-2">
        <div class="grid min-w-0 gap-1.5 sm:col-span-2">
          <Label :for="`${fieldId}-display-name`">Anzeigename</Label>
          <Input
            :id="`${fieldId}-display-name`"
            :model-value="draft.display_name"
            required
            maxlength="120"
            :disabled="busy"
            @update:model-value="updateDisplayName"
          />
        </div>

        <div class="grid min-w-0 gap-1.5">
          <Label :for="`${fieldId}-locale`">Sprache</Label>
          <Select
            :id="`${fieldId}-locale`"
            :model-value="draft.locale"
            :disabled="busy"
            @update:model-value="updateLocale"
          >
            <option value="de">Deutsch</option>
            <option value="en">English</option>
          </Select>
        </div>

        <div class="grid min-w-0 gap-1.5">
          <Label :for="`${fieldId}-time-zone`">Zeitzone</Label>
          <Select
            :id="`${fieldId}-time-zone`"
            :model-value="draft.time_zone"
            :disabled="busy"
            @update:model-value="updateTimeZone"
          >
            <option v-for="zone in zoneOptions" :key="zone" :value="zone">
              {{ zone }}
            </option>
          </Select>
        </div>

        <template v-if="mode === 'full'">
          <div class="grid min-w-0 gap-1.5">
            <Label :for="`${fieldId}-phone`">Telefon</Label>
            <Input
              :id="`${fieldId}-phone`"
              :model-value="draft.phone"
              type="tel"
              autocomplete="tel"
              maxlength="50"
              :disabled="busy"
              @update:model-value="(val) => updateField('phone', val ?? '')"
            />
          </div>

          <div class="grid min-w-0 gap-1.5">
            <Label :for="`${fieldId}-country`">Land</Label>
            <Input
              :id="`${fieldId}-country`"
              :model-value="draft.country"
              autocomplete="country-name"
              maxlength="100"
              :disabled="busy"
              @update:model-value="(val) => updateField('country', val ?? '')"
            />
          </div>

          <div class="grid min-w-0 gap-1.5">
            <Label :for="`${fieldId}-bio-de`">Kurzprofil (Deutsch)</Label>
            <Textarea
              :id="`${fieldId}-bio-de`"
              :model-value="draft.bio_de"
              rows="3"
              maxlength="4000"
              :disabled="busy"
              :aria-describedby="`${fieldId}-bio-de-count`"
              @update:model-value="(val) => updateField('bio_de', val ?? '')"
            />
            <p :id="`${fieldId}-bio-de-count`" class="text-right text-xs text-muted-foreground tabular-nums">
              {{ draft.bio_de.length }} / 4000
            </p>
          </div>

          <div class="grid min-w-0 gap-1.5">
            <Label :for="`${fieldId}-bio-en`">Kurzprofil (Englisch)</Label>
            <Textarea
              :id="`${fieldId}-bio-en`"
              :model-value="draft.bio_en"
              rows="3"
              maxlength="4000"
              :disabled="busy"
              :aria-describedby="`${fieldId}-bio-en-count`"
              @update:model-value="(val) => updateField('bio_en', val ?? '')"
            />
            <p :id="`${fieldId}-bio-en-count`" class="text-right text-xs text-muted-foreground tabular-nums">
              {{ draft.bio_en.length }} / 4000
            </p>
          </div>

          <div class="grid min-w-0 gap-2 sm:col-span-2">
            <div class="flex flex-wrap items-baseline justify-between gap-2">
              <Label :for="`${fieldId}-languages`">Unterrichtssprachen</Label>
              <span class="text-xs text-muted-foreground tabular-nums">
                {{ draft.languages.length }} / {{ MAX_LANGUAGES }}
              </span>
            </div>
            <div v-if="draft.languages.length" class="flex min-w-0 flex-wrap gap-2">
              <Badge
                v-for="(tag, index) in draft.languages"
                :key="tag"
                variant="secondary"
                class="max-w-full gap-1 py-1 pr-1 pl-2.5 whitespace-normal"
              >
                <span class="wrap-anywhere">{{ tag }}</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  shape="pill"
                  class="size-5 text-muted-foreground hover:text-foreground"
                  :aria-label="`${tag} entfernen`"
                  :disabled="busy"
                  @click="removeTag('languages', index)"
                >
                  <X class="size-3" aria-hidden="true" />
                </Button>
              </Badge>
            </div>
            <div class="flex min-w-0 flex-col gap-2 sm:flex-row">
              <Input
                :id="`${fieldId}-languages`"
                v-model="languageInput"
                :maxlength="MAX_LANGUAGE_WIDTH"
                placeholder="z. B. Deutsch"
                :disabled="busy"
                class="flex-1"
                @keydown.enter.prevent="addTag('languages')"
              />
              <Button
                type="button"
                variant="outline"
                shape="pill"
                :disabled="busy || !languageInput.trim()"
                @click="addTag('languages')"
              >
                <Plus aria-hidden="true" />Hinzufügen
              </Button>
            </div>
          </div>

          <div class="grid min-w-0 gap-1.5 sm:col-span-2">
            <Label :for="`${fieldId}-experience`">Unterrichtserfahrung</Label>
            <Textarea
              :id="`${fieldId}-experience`"
              :model-value="draft.teaching_experience"
              rows="4"
              maxlength="4000"
              :disabled="busy"
              :aria-describedby="`${fieldId}-experience-count`"
              @update:model-value="(val) => updateField('teaching_experience', val ?? '')"
            />
            <p
              :id="`${fieldId}-experience-count`"
              class="text-right text-xs text-muted-foreground tabular-nums"
            >
              {{ draft.teaching_experience.length }} / 4000
            </p>
          </div>

          <div class="grid min-w-0 gap-2 sm:col-span-2">
            <div class="flex flex-wrap items-baseline justify-between gap-2">
              <Label :for="`${fieldId}-labels`">Stichwörter / Labels</Label>
              <span class="text-xs text-muted-foreground tabular-nums">
                {{ draft.labels.length }} / {{ MAX_LABELS }}
              </span>
            </div>
            <div v-if="draft.labels.length" class="flex min-w-0 flex-wrap gap-2">
              <Badge
                v-for="(tag, index) in draft.labels"
                :key="tag"
                variant="info"
                class="max-w-full gap-1 py-1 pr-1 pl-2.5 whitespace-normal"
              >
                <span class="wrap-anywhere">{{ tag }}</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  shape="pill"
                  class="size-5 text-muted-foreground hover:text-foreground"
                  :aria-label="`${tag} entfernen`"
                  :disabled="busy"
                  @click="removeTag('labels', index)"
                >
                  <X class="size-3" aria-hidden="true" />
                </Button>
              </Badge>
            </div>
            <div class="flex min-w-0 flex-col gap-2 sm:flex-row">
              <Input
                :id="`${fieldId}-labels`"
                v-model="labelInput"
                :maxlength="MAX_LABEL_WIDTH"
                placeholder="z. B. Coaching"
                :disabled="busy"
                class="flex-1"
                @keydown.enter.prevent="addTag('labels')"
              />
              <Button
                type="button"
                variant="outline"
                shape="pill"
                :disabled="busy || !labelInput.trim()"
                @click="addTag('labels')"
              >
                <Plus aria-hidden="true" />Hinzufügen
              </Button>
            </div>
          </div>
        </template>
      </div>

      <Alert v-if="noticeMessage" tone="success">{{ noticeMessage }}</Alert>
      <Alert v-if="errorMessage" tone="destructive">{{ errorMessage }}</Alert>

      <div class="flex flex-wrap gap-2">
        <Button type="submit" shape="pill" :disabled="!canSubmit">
          <Save aria-hidden="true" />Speichern
        </Button>
        <Button variant="outline" shape="pill" :disabled="busy" @click="load()">Neu laden</Button>
        <Button type="button" variant="outline" shape="pill" :disabled="busy" @click="cancelEdit"
          >Abbrechen</Button
        >
      </div>
    </form>
  </component>
</template>
