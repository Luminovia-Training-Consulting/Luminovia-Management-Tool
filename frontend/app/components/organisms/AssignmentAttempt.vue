<script setup lang="ts">
import {ref} from 'vue'
import {reviewFields,type Attempt,type Change} from '~/lib/course-assignments'
import {courseTime} from '~/lib/course-library'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Button from '~/components/ui/Button.vue'
const props=defineProps<{row:Attempt;zone:string;review:boolean;disabled:boolean;canDownload?:boolean}>()
const emit=defineEmits<{change:[item:Change];download:[]}>()
const form=ref(reviewFields(props.row))
const states={draft:'Entwurf',revision_requested:'Überarbeitung erbeten',released:'Freigegeben'}
</script>
<template>
<article class="grid gap-2 rounded-lg border p-3">
<h4 class="font-semibold">{{row.team_title||row.display_name}} · Versuch {{row.attempt_no}}</h4>
<p>{{courseTime(row.submitted_at,zone)}} · {{row.file_name}}</p>
<Button v-if="row.file_version_id && canDownload" variant="outline" :disabled="disabled" @click="emit('download')">Abgabe herunterladen</Button>
<template v-if="row.review">
<p>{{states[row.review.state]}} · {{row.review.scores.reduce((a,b)=>a+b,0)}} / {{row.rubric.reduce((sum,c)=>sum+(c.levels.at(-1)?.points??0),0)}} Punkte</p>
<p class="whitespace-pre-wrap">{{row.review.feedback}}</p>
</template>
<p v-else>Noch nicht bewertet</p>
<details v-if="review">
<summary class="cursor-pointer py-3">Abgabe bewerten</summary>
<form @submit.prevent="emit('change',{action:'review',attempt:row.id,fields:form})">
<fieldset :disabled="disabled" class="grid min-w-0 gap-2">
<label v-for="(criterion,index) in row.rubric" :key="criterion.label">{{criterion.label}}
<Select v-model="form.scores[index]"><option v-for="level in criterion.levels" :key="level.points" :value="String(level.points)">{{level.label}} · {{level.points}}</option></Select>
</label>
<label>Feedback<Textarea v-model="form.feedback" :required="form.state==='revision_requested'" maxlength="4000"/></label>
<label>Interne Notiz<Textarea v-model="form.private_note" maxlength="4000"/></label>
<label>Status<Select :model-value="form.state" @update:model-value="form.state=$event==='released'||$event==='revision_requested'?$event:'draft'">
<option v-for="(label,key) in states" :key="key" :value="key">{{label}}</option>
</Select></label>
<Button type="submit">{{form.state==='released'?'Bewertung freigeben':form.state==='revision_requested'?'Überarbeitung anfordern':'Bewertungsentwurf speichern'}}</Button>
</fieldset>
</form>
</details>
</article>
</template>
