<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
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
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
const props = withDefaults(
  defineProps<{
    ctx: CompanyContext
    company: ActiveCompany
    autoLoadBlocks?: boolean
    autoLoadRoster?: boolean
    embedded?: boolean
  }>(),
  { autoLoadBlocks: true, autoLoadRoster: true, embedded: false },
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
  notice = ref(''),
  noticeTone = ref<'info' | 'success' | 'destructive'>('info')
const blockedCount = computed(() => list.value?.rows.filter((row) => row.blocked).length ?? 0)
const clientFilterActive = computed(() => Boolean(list.value && !list.value.more && !applied.value.trim()))
const visibleRows = computed(() => {
  const rows = list.value?.rows ?? []
  const term = clientFilterActive.value ? search.value.trim().toLocaleLowerCase('de') : ''
  return rows.filter((row) => {
    if (blockedOnly.value && !row.blocked) return false
    if (term && !row.display_name.toLocaleLowerCase('de').includes(term)) return false
    return true
  })
})
async function request(action: () => Promise<void>, mutation = false, onConflict?: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  notice.value = ''
  try {
    await action()
    if (mutation && !ctx.signal.aborted) {
      notice.value = 'Änderung bestätigt.'
      noticeTone.value = 'success'
    }
  } catch (error) {
    if (onConflict && isBlockConflict(error) && !ctx.signal.aborted) {
      try {
        await onConflict()
        if (!ctx.signal.aborted) {
          notice.value = 'Der Status hat sich geändert. Der aktuelle Stand wurde neu geladen.'
          noticeTone.value = 'info'
        }
        return
      } catch {
        // Fall through to full reset if reload also fails.
      }
    }
    if (!ctx.signal.aborted) {
      notice.value = 'Keine Bestätigung. Der zuletzt geladene Stand bleibt sichtbar; bitte aktualisieren.'
      noticeTone.value = 'destructive'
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
async function loadList(preserveApplied = false) {
  if (!preserveApplied) applied.value = search.value
  list.value = await restrictions(ctx, props.company, applied.value)
}
async function reloadBoth() {
  const [rosterResult, blocksResult] = await Promise.allSettled([loadRoster(), loadList(true)])
  if (rosterResult.status === 'rejected' && blocksResult.status === 'rejected') {
    throw rosterResult.reason
  }
}
function assign(id: string, remove: boolean) {
  const previous = roster.value
  if (!previous) return
  void request(async () => {
    await changeRoster(ctx, props.company, previous, id, remove)
    await reloadBoth()
  }, true)
}
function toggle(entry: CompanyLecturerBlock) {
  const previous = list.value
  if (!previous) return
  void request(
    async () => {
      await setRestriction(ctx, props.company, previous, entry)
      await reloadBoth()
    },
    true,
    reloadBoth,
  )
}
let searchTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(searchTimer))
watch(search, (value) => {
  clearTimeout(searchTimer)
  if (!list.value || value === applied.value || clientFilterActive.value) return
  searchTimer = setTimeout(() => {
    if (busy.value) return
    void request(loadList)
  }, 350)
})
onMounted(() => {
  if (props.autoLoadBlocks && props.autoLoadRoster) {
    void request(reloadBoth)
  } else if (props.autoLoadBlocks) {
    void request(loadList)
  } else if (props.autoLoadRoster) {
    void request(loadRoster)
  }
})
</script>
<template>
  <section class="grid min-w-0 gap-4 text-sm" :class="embedded ? '' : 'border-t border-hairline/80 pt-3'">
    <div class="grid min-w-0 gap-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display font-semibold">Lehrkräfte</h3>
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="request(loadRoster)">{{
          roster ? 'Liste aktualisieren' : 'Lehrkräfte anzeigen'
        }}</Button>
      </div>
      <template v-if="roster">
        <AsyncState v-if="!roster.members.length" state="empty" message="Keine zugeordneten Lehrkräfte." />
        <ul v-else class="divide-y divide-hairline/80">
          <li
            v-for="row in roster.members"
            :key="row.id"
            class="list-row-virtual flex flex-wrap items-center justify-between gap-2 py-2.5 wrap-anywhere"
          >
            <span class="font-medium">{{ row.display_name }}</span>
            <div v-if="pending === row.id" class="flex flex-wrap items-center gap-2">
              <span class="text-xs text-muted-foreground">Zuordnung zu {{ company.name }} aufheben?</span>
              <Button
                size="sm"
                shape="pill"
                variant="destructive"
                :disabled="busy"
                @click="assign(row.id, true)"
              >
                Entfernen bestätigen
              </Button>
              <Button size="sm" shape="pill" :disabled="busy" variant="ghost" @click="pending = ''"
                >Abbrechen</Button
              >
            </div>
            <Button v-else size="sm" shape="pill" variant="ghost" :disabled="busy" @click="pending = row.id">
              Zuordnung aufheben
            </Button>
          </li>
        </ul>
        <div v-if="roster.can_add && roster.candidates.length" class="grid gap-2">
          <label class="grid gap-1 text-sm font-medium">
            <span>Lehrkraft auswählen</span>
            <Select v-model="candidate" :disabled="busy">
              <option value="">Bitte auswählen</option>
              <option v-for="row in roster.candidates" :key="row.id" :value="row.id">
                {{ row.display_name }}
              </option>
            </Select>
          </label>
          <Button
            shape="pill"
            class="justify-self-start"
            :disabled="busy || !candidate"
            @click="assign(candidate, false)"
          >
            Zuordnen
          </Button>
        </div>
      </template>
    </div>

    <div class="grid min-w-0 gap-3 border-t border-hairline/80 pt-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display font-semibold">Dozentensperren</h3>
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="request(loadList)">{{
          list ? 'Sperren aktualisieren' : 'Sperren laden'
        }}</Button>
      </div>
      <p class="text-muted-foreground">
        Sowohl durch das Unternehmen als auch durch die Verwaltung gesetzte Sperren werden hier angezeigt und
        können gesetzt oder aufgehoben werden. Eine Sperre entzieht den Zugriff auf Kurse dieses Unternehmens
        und verhindert neue Zuweisungen.
      </p>
      <template v-if="list">
        <form class="flex flex-wrap items-end gap-2" @submit.prevent="request(loadList)">
          <SearchField
            v-model="search"
            class="min-w-48 flex-1"
            label="Lehrkraft suchen"
            maxlength="120"
            :disabled="busy"
          />
          <Button type="submit" variant="outline" shape="pill" :disabled="busy">Suchen</Button>
        </form>
        <div class="flex flex-wrap items-center gap-2">
          <Badge :variant="blockedCount > 0 ? 'destructive' : 'secondary'" class="tabular-nums">
            Gesperrt: {{ blockedCount }}
          </Badge>
          <Button
            size="sm"
            shape="pill"
            :variant="blockedOnly ? 'tinted' : 'outline'"
            :aria-pressed="blockedOnly"
            :disabled="busy"
            @click="blockedOnly = !blockedOnly"
          >
            Nur gesperrte
          </Button>
        </div>
        <Alert v-if="!list.can_write" tone="info">Sperren können derzeit nur eingesehen werden.</Alert>
        <AsyncState v-if="!list.rows.length" state="empty" message="Keine passenden Lehrkräfte." />
        <AsyncState
          v-else-if="!visibleRows.length"
          state="empty"
          message="Keine gesperrten Lehrkräfte in dieser Auswahl."
        />
        <ul v-else class="divide-y divide-hairline/80">
          <li
            v-for="row in visibleRows"
            :key="row.lecturer_id"
            class="list-row-virtual grid gap-2 py-2.5 wrap-anywhere"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <strong>{{ row.display_name }}</strong>
                <Badge :variant="row.blocked ? 'destructive' : 'success'">
                  {{ row.blocked ? 'Gesperrt' : 'Freigegeben' }}
                </Badge>
              </div>
              <Button
                v-if="list.can_write && selected !== row"
                size="sm"
                shape="pill"
                variant="outline"
                :disabled="busy"
                @click="selected = row"
              >
                {{ row.blocked ? 'Freigeben' : 'Sperren' }}
              </Button>
            </div>
            <div v-if="list.can_write && selected === row" class="grid gap-2">
              <p class="text-xs text-muted-foreground">
                {{
                  row.blocked
                    ? 'Der Zugriff wird bei bestehender Berechtigung wiederhergestellt.'
                    : 'Die Sperre entzieht den Zugriff auf Kurse dieses Unternehmens und verhindert neue Zuweisungen. Buchungen und Abrechnungen bleiben erhalten.'
                }}
              </p>
              <div class="flex flex-wrap gap-2">
                <Button size="sm" shape="pill" :disabled="busy" @click="toggle(row)">
                  {{ row.blocked ? 'Freigabe' : 'Sperre' }} bestätigen
                </Button>
                <Button size="sm" shape="pill" :disabled="busy" variant="ghost" @click="selected = undefined">
                  Abbrechen
                </Button>
              </div>
            </div>
          </li>
        </ul>
        <p v-if="list.more" class="text-xs text-muted-foreground">
          Bitte die Suche für weitere Treffer eingrenzen.
        </p>
      </template>
    </div>
    <Alert v-if="notice" :tone="noticeTone">{{ notice }}</Alert>
  </section>
</template>
