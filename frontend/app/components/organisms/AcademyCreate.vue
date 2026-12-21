<script setup lang="ts">
import { ref, watch } from 'vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import AcademyScope from '~/components/molecules/AcademyScope.vue'
import type { Creation, Scope } from '~/lib/academy-admin'
import type { AcademyAdministration } from '~/lib/academy-schema'
const props = defineProps<{ kind: Creation['kind']; directory: AcademyAdministration; busy: boolean }>()
const emit = defineEmits<{ create: [entry: Creation, requestId: string] }>()
const name = ref('')
const email = ref('')
const password = ref('')
const mode = ref<'invite' | 'password'>('invite')
const scope = ref<Scope>({ role: 'lecturer', organisation_id: null })
const zone = ref(Intl.DateTimeFormat().resolvedOptions().timeZone)
let key: string | undefined
watch(
  [name, email, password, mode, scope, zone],
  () => {
    key = undefined
  },
  { flush: 'sync' },
)
function submit() {
  if (props.busy) return
  key ??= crypto.randomUUID()
  const entry: Creation =
    props.kind === 'organisation'
      ? { kind: 'organisation', name: name.value, zone: zone.value }
      : {
          kind: 'account',
          data: {
            ...scope.value,
            display_name: name.value,
            email: email.value,
            mode: mode.value,
            ...(mode.value === 'password' ? { password: password.value } : {}),
          },
        }
  emit('create', entry, key)
}
</script>
<template>
  <form @submit.prevent="submit">
    <fieldset :disabled="busy" class="grid min-w-0 gap-4 text-sm">
      <label class="grid gap-1"
        >{{ kind === 'organisation' ? 'Name der Organisation' : 'Anzeigename'
        }}<Input v-model="name" required :maxlength="kind === 'organisation' ? 200 : 120"
      /></label>
      <label v-if="kind === 'organisation'" class="grid gap-1"
        >Zeitzone<Input v-model="zone" required maxlength="80" placeholder="Europe/Berlin"
      /></label>
      <template v-else>
        <label class="grid gap-1"
          >E-Mail-Adresse<Input v-model="email" type="email" autocomplete="off" maxlength="254" required
        /></label>
        <AcademyScope v-model="scope" label="Rolle" :directory="directory" />
        <label class="grid gap-1"
          >Zugang<Select v-model="mode" @change="password = ''"
            ><option value="invite">Einladung per E-Mail</option>
            <option value="password">Mit Startpasswort anlegen</option></Select
          ></label
        >
        <label v-if="mode === 'password'" class="grid gap-1"
          >Startpasswort<Input
            v-model="password"
            type="password"
            autocomplete="new-password"
            minlength="8"
            maxlength="128"
            required
        /></label>
      </template>
      <Button type="submit">{{
        kind === 'organisation'
          ? 'Organisation speichern'
          : mode === 'invite'
            ? 'Konto anlegen und einladen'
            : 'Konto anlegen'
      }}</Button>
    </fieldset>
  </form>
</template>
