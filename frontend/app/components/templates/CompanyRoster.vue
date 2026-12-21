<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, shallowRef } from 'vue'
import {
  isBlockConflict,
  readRoster,
  changeRoster,
  restrictions,
  setRestriction,
  type Roster,
  type Restrictions,
  type CompanyLecturerBlock,
} from '~/lib/company-roster'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
const props = withDefaults(
  defineProps<{ ctx: CompanyContext; company: ActiveCompany; autoLoadBlocks?: boolean }>(),
  { autoLoadBlocks: false },
)
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
const roster = shallowRef<Roster>(),
  list = shallowRef<Restrictions>()
const selected = shallowRef<CompanyLecturerBlock>(),
  candidate = ref(''),
  search = ref(''),
  applied = ref(''),
  blockedOnly = ref(false)
const pending = ref(''),
  busy = ref(false),
  notice = ref('')
const blockedCount = computed(() => list.value?.rows.filter((row) => row.blocked).length ?? 0)
const visibleRows = computed(() => {
  const rows = list.value?.rows ?? []
  return blockedOnly.value ? rows.filter((row) => row.blocked) : rows
})
async function request(action: () => Promise<void>, mutation = false, onConflict?: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  notice.value = ''
  try {
    await action()
    if (mutation && !ctx.signal.aborted) notice.value = 'Änderung bestätigt.'
  } catch (error) {
    if (onConflict && isBlockConflict(error) && !ctx.signal.aborted) {
      try {
        await onConflict()
        if (!ctx.signal.aborted)
          notice.value = 'Der Status hat sich geändert. Der aktuelle Stand wurde neu geladen.'
        return
      } catch {
        // Fall through to full reset if reload also fails.
      }
    }
    if (!ctx.signal.aborted) {
      roster.value = undefined
      list.value = undefined
      notice.value = 'Keine Bestätigung. Bitte den aktuellen Stand erneut abrufen.'
    }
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
  void request(
    async () => {
      await setRestriction(ctx, props.company, previous, entry)
      list.value = await restrictions(ctx, props.company, applied.value)
      roster.value = undefined
    },
    true,
    async () => {
      list.value = await restrictions(ctx, props.company, applied.value)
      roster.value = undefined
    },
  )
}
onMounted(() => {
  if (props.autoLoadBlocks) void request(loadList)
})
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
    <div class="grid min-w-0 gap-3 border-t pt-3">
      <h3 class="font-semibold">Dozentensperren</h3>
      <p class="text-muted-foreground">
        Sowohl durch das Unternehmen als auch durch die Verwaltung gesetzte Sperren werden hier angezeigt und
        können gesetzt oder aufgehoben werden. Eine Sperre entzieht den Zugriff auf Kurse dieses Unternehmens
        und verhindert neue Zuweisungen.
      </p>
      <Button variant="outline" :disabled="busy" @click="request(loadList)">{{
        list ? 'Sperren aktualisieren' : 'Zugriffssperren prüfen'
      }}</Button>
      <template v-if="list">
        <form class="grid gap-2" @submit.prevent="request(loadList)">
          <SearchField v-model="search" label="Lehrkraft suchen" maxlength="120" :disabled="busy" /><Button
            type="submit"
            variant="outline"
            :disabled="busy"
            >Suchen</Button
          >
        </form>
        <div class="flex flex-wrap items-center gap-2">
          <Badge :variant="blockedCount > 0 ? 'destructive' : 'secondary'"
            >Gesperrt: {{ blockedCount }}</Badge
          >
          <Button
            size="sm"
            :variant="blockedOnly ? 'default' : 'outline'"
            :aria-pressed="blockedOnly"
            :disabled="busy"
            @click="blockedOnly = !blockedOnly"
            >Nur gesperrte</Button
          >
        </div>
        <p v-if="!list.can_write" class="text-muted-foreground">
          Sperren können derzeit nur eingesehen werden.
        </p>
        <p v-if="!list.rows.length">Keine passenden Lehrkräfte.</p>
        <p v-else-if="!visibleRows.length">Keine gesperrten Lehrkräfte in dieser Auswahl.</p>
        <ul v-else class="divide-y">
          <li v-for="row in visibleRows" :key="row.lecturer_id" class="grid gap-2 py-2 wrap-anywhere">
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
    </div>
    <p v-if="notice" role="status">{{ notice }}</p>
  </section>
</template>
