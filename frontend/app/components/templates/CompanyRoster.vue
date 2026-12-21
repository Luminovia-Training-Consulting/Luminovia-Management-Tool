<script setup lang="ts">
import { ref, shallowRef, onScopeDispose } from 'vue'
import {
  readRoster,
  changeRoster,
  restrictions,
  setRestriction,
  type Roster,
  type Restrictions,
  type CompanyLecturerBlock,
} from '~/lib/company-roster'
import type { Company, CompanyContext } from '~/lib/company-directory'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ ctx: CompanyContext; company: Company }>()
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
const roster = shallowRef<Roster>(),
  list = shallowRef<Restrictions>()
const selected = shallowRef<CompanyLecturerBlock>(),
  candidate = ref(''),
  search = ref(''),
  applied = ref('')
const pending = ref(''),
  busy = ref(false),
  notice = ref('')
async function request(action: () => Promise<void>, mutation = false) {
  if (busy.value) return
  busy.value = true
  notice.value = ''
  try {
    await action()
    if (mutation) notice.value = 'Änderung bestätigt.'
  } catch {
    roster.value = undefined
    list.value = undefined
    notice.value = 'Keine Bestätigung. Bitte den aktuellen Stand erneut abrufen.'
  } finally {
    busy.value = false
    pending.value = ''
    selected.value = undefined
    candidate.value = ''
  }
}
async function loadRoster() {
  roster.value = await readRoster(ctx, props.company)
}
async function loadList() {
  applied.value = search.value
  list.value = await restrictions(ctx, props.company, applied.value)
}
function assign(id: string, remove: boolean) {
  const previous = roster.value
  if (!previous) return
  void request(async () => {
    await changeRoster(ctx, props.company, previous, id, remove)
    await loadRoster()
    list.value = undefined
  }, true)
}
function toggle(entry: CompanyLecturerBlock) {
  const previous = list.value
  if (!previous) return
  void request(async () => {
    await setRestriction(ctx, props.company, previous, entry)
    list.value = await restrictions(ctx, props.company, applied.value)
    roster.value = undefined
  }, true)
}
</script>
<template>
  <section class="grid min-w-0 gap-3 border-t pt-3 text-sm">
    <h3 class="font-semibold">Lehrkräfte</h3>
    <Button variant="outline" :disabled="busy" @click="request(loadRoster)">{{
      roster ? 'Liste aktualisieren' : 'Lehrkräfte anzeigen'
    }}</Button>
    <template v-if="roster">
      <ul class="divide-y">
        <li v-for="row in roster.members" :key="row.id" class="grid gap-1 py-2 wrap-anywhere">
          {{ row.display_name }}
          <div v-if="pending === row.id">
            <p>Zuordnung zu {{ company.name }} aufheben?</p>
            <Button size="sm" :disabled="busy" @click="assign(row.id, true)">Entfernen bestätigen</Button>
            <Button size="sm" :disabled="busy" variant="ghost" @click="pending = ''">Abbrechen</Button>
          </div>
          <Button v-else size="sm" variant="ghost" :disabled="busy" @click="pending = row.id"
            >Zuordnung aufheben</Button
          >
        </li>
      </ul>
      <p v-if="!roster.members.length">Keine zugeordneten Lehrkräfte.</p>
      <template v-if="roster.can_add && roster.candidates.length">
        <label
          >Lehrkraft auswählen<Select v-model="candidate" :disabled="busy"
            ><option value="">Bitte auswählen</option>
            <option v-for="row in roster.candidates" :key="row.id" :value="row.id">
              {{ row.display_name }}
            </option></Select
          ></label
        >
        <Button :disabled="busy || !candidate" @click="assign(candidate, false)">Zuordnen</Button>
      </template></template
    >
    <Button variant="outline" :disabled="busy" @click="request(loadList)">Zugriffssperren prüfen</Button>
    <template v-if="list">
      <form class="grid gap-2" @submit.prevent="request(loadList)">
        <SearchField v-model="search" label="Lehrkraft suchen" maxlength="120" :disabled="busy" /><Button
          type="submit"
          variant="outline"
          :disabled="busy"
          >Suchen</Button
        >
      </form>
      <p v-if="!list.rows.length">Keine passenden Lehrkräfte.</p>
      <ul class="divide-y">
        <li v-for="row in list.rows" :key="row.lecturer_id" class="grid gap-2 py-2 wrap-anywhere">
          <strong>{{ row.display_name }} · {{ row.blocked ? 'Gesperrt' : 'Freigegeben' }}</strong>
          <template v-if="list.can_write">
            <template v-if="selected === row">
              <p>
                {{
                  row.blocked
                    ? 'Der Zugriff wird bei bestehender Berechtigung wiederhergestellt.'
                    : 'Die Sperre entzieht den Zugriff auf Kurse dieses Unternehmens und verhindert neue Zuweisungen. Buchungen und Abrechnungen bleiben erhalten.'
                }}
              </p>
              <Button :disabled="busy" @click="toggle(row)"
                >{{ row.blocked ? 'Freigabe' : 'Sperre' }} bestätigen</Button
              ><Button :disabled="busy" variant="ghost" @click="selected = undefined">Abbrechen</Button>
            </template>
            <Button v-else size="sm" variant="outline" :disabled="busy" @click="selected = row">{{
              row.blocked ? 'Freigeben' : 'Sperren'
            }}</Button>
          </template>
        </li>
      </ul>
      <p v-if="list.more">Bitte die Suche für weitere Treffer eingrenzen.</p>
    </template>
    <p v-if="notice" role="status">{{ notice }}</p>
  </section>
</template>
