<script setup lang="ts">
import { computed, ref, shallowRef, onScopeDispose } from 'vue'
import {
  type CompanyContext,
  type Company,
  type CompanyParticipant,
  companyFailure,
  readCompanyParticipants,
} from '~/lib/company-directory'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ ctx: CompanyContext; company: Company }>()
const rows = shallowRef<CompanyParticipant[]>()
const open = ref(false)
const failed = ref<'unavailable' | 'denied'>()
const search = ref('')
const limit = ref(25)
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
function close() {
  controller?.abort()
  open.value = false
  rows.value = undefined
  search.value = ''
  limit.value = 25
}
onScopeDispose(close)
async function load() {
  controller?.abort()
  controller = new AbortController()
  const signal = AbortSignal.any([controller.signal, props.ctx.signal])
  open.value = true
  failed.value = undefined
  try {
    const result = await readCompanyParticipants({ ...props.ctx, signal }, props.company)
    if (!signal.aborted) rows.value = result
  } catch (error) {
    if (!signal.aborted) failed.value = companyFailure(error)
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-3 border-t border-hairline pt-4 text-sm">
    <Button variant="outline" :aria-expanded="open" @click="open ? close() : load()">{{
      open ? 'Teilnehmende ausblenden' : 'Teilnehmende anzeigen'
    }}</Button>
    <template v-if="open">
      <AsyncState v-if="failed" :state="failed" @retry="load" />
      <AsyncState v-else-if="!rows" state="loading" />
      <template v-else>
        <SearchField
          v-model="search"
          label="Teilnehmende suchen"
          placeholder="Name, ID oder Klasse"
          @update:model-value="limit = 25"
        />
        <p role="status" class="text-muted-foreground">{{ visible.length }} von {{ rows.length }} Personen</p>
        <ul class="divide-y">
          <li
            v-for="person in visible.slice(0, limit)"
            :key="person.user_id"
            class="grid gap-1 py-2 wrap-anywhere"
          >
            <strong>{{ person.display_name }}</strong>
            <span class="text-xs text-muted-foreground">{{
              [person.luminovia_user_id, person.company_reference, person.class_name]
                .filter(Boolean)
                .join(' · ')
            }}</span>
          </li>
        </ul>
        <Button v-if="limit < visible.length" variant="outline" @click="limit += 25"
          >Weitere Personen anzeigen</Button
        >
      </template>
    </template>
  </section>
</template>
