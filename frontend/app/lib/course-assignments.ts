import {z} from 'zod'
import {DateTime} from 'luxon'
import {assignmentDefinition,assignmentActionResult,courseAssignmentsProjection,rubricIsOrdered,blankCriterion,assignmentTeamInput,type CourseAssignment,type CourseAssignmentAttempt,type CourseAssignmentsProjection} from '../../shared/courses/course-assignment-schema'
import {zonedInstantForScheduleEdit} from '../../shared/courses/dates'
import {courseRpc} from './course-request'
import type {TemplateContext} from './template-library'
import type {CourseWorkspace} from './course-workspace'

export type Task=CourseAssignment
export type Attempt=CourseAssignmentAttempt
export type Projection=CourseAssignmentsProjection
export const criterion=blankCriterion
export function taskFields(zone:string,task?:Task){
 return {
 title:task?.title??'',instructions:task?.instructions??'',due_at:task?DateTime.fromISO(task.due_at,{zone}).toFormat("yyyy-MM-dd'T'HH:mm"):'',max_attempts:String(task?.max_attempts??1),
 rubric:task?structuredClone(task.rubric):[criterion()]
 }
}
export function taskPayload(fields:ReturnType<typeof taskFields>,zone:string,task?:Task){
 const due_at=zonedInstantForScheduleEdit(fields.due_at,zone,task?.due_at,zone)
 const result=assignmentDefinition.parse({...fields,due_at,max_attempts:Number(fields.max_attempts)})
 if(!rubricIsOrdered(result.rubric))throw new Error('rubric')
 return result
}
export function reviewFields(attempt:Attempt){
 return {feedback:attempt.review?.feedback??'',private_note:attempt.review?.private_note??'',scores:attempt.rubric.map((_,i)=>String(attempt.review?.scores[i]??0)),state:attempt.review?.state??'draft'}
}
export async function readAssignments(ctx:TemplateContext,room:CourseWorkspace,key:string,offset:number){
 if(!room.lms||!(room.access.staff||room.access.learner||(!room.academy&&room.access.client)))throw new Error('denied')
 const data=courseAssignmentsProjection.parse(await courseRpc(ctx,'course_assignments',{p_run_id:room.id,p_assignment_id:key?z.uuid().parse(key):null,p_offset:z.int().nonnegative().parse(offset)}))
 if((data.detail?.assignment_id??'')!==key||new Set(data.assignments.map(task=>task.id)).size!==data.assignments.length)throw new Error('scope')
 return data
}
type Management={action:'save';id:string;payload:ReturnType<typeof taskPayload>}|{action:'publish'}|{action:'extend';user:string;date:string}|{action:'save_team';payload:z.infer<typeof assignmentTeamInput>}|{action:'remove_team';id:string}
export type Change=Management|{action:'review';attempt:string;fields:ReturnType<typeof reviewFields>}|{action:'submit';version:string}
export function assignmentRequest(room:CourseWorkspace,view:Projection,actor:string,change:Change){
 if(!room.writable||!room.lms||(!view.can_manage&&change.action!=='submit'))throw new Error('denied')
 const task=view.detail
 const fields=(p_payload:unknown,p_expected_version:number,p_assignment_id=task?.assignment_id)=>({p_run_id:room.id,p_assignment_id:z.uuid().parse(p_assignment_id),p_action:change.action,p_payload,p_expected_version})
 if(change.action==='save'){
 if((task&&task.assignment_id!==change.id)||!rubricIsOrdered(change.payload.rubric))throw new Error('scope')
 return fields(assignmentDefinition.parse(change.payload),task?.version??0,change.id)
 }
 if(!task)throw new Error('scope')
 if(change.action==='publish')return fields({},task.version)
 if(change.action==='submit'){
 if(!room.access.learner||!task.can_submit||task.version!==task.published_version)throw new Error('denied')
 return fields({file_version_id:z.uuid().parse(change.version)},task.version)
 }
 if(change.action==='extend'){
 if(actor===change.user||!task.published_version||!room.roster?.some(row=>row.user_id===change.user&&row.status==='enrolled'))throw new Error('denied')
 const extension=task.extensions.find(e=>e.user_id===change.user)
 const due_at=z.iso.datetime({offset:true}).parse(change.date)
 if(Date.parse(due_at)<=Math.max(Date.now(),Date.parse(extension?.due_at??task.due_at)))throw new Error('deadline')
 return fields({user_id:change.user,due_at},extension?.version??0)
 }
 if(!room.access.staff)throw new Error('denied')
 if(change.action==='save_team'||change.action==='remove_team'){
 const id=change.action==='save_team'?change.payload.team_id:change.id
 const team=task.teams.find(row=>row.id===id)
 if(team?.locked)throw new Error('locked')
 if(change.action==='remove_team'){
 if(!team)throw new Error('denied')
 return fields({team_id:id},team.version)
 }
 const payload=assignmentTeamInput.parse(change.payload)
 if(payload.member_ids.some(id=>!room.roster?.some(row=>row.user_id===id&&row.status==='enrolled'))||new Set(payload.member_ids).size!==payload.member_ids.length||(payload.rubric&&!rubricIsOrdered(payload.rubric)))throw new Error('team')
 return fields(payload,team?.version??0)
 }
 const attempt=task.attempts.find(row=>row.id===change.attempt)
 if(!attempt||actor===attempt.user_id||attempt.import_eligible===false)throw new Error('denied')
 const {feedback,private_note,state}=change.fields
 const scores=change.fields.scores.map(Number)
 if((state==='revision_requested'&&!feedback.trim())||scores.length!==attempt.rubric.length||attempt.rubric.some((item,index)=>!item.levels.some(level=>level.points===scores[index])))throw new Error('review')
 return fields({attempt_id:attempt.id,scores,feedback,private_note,state},attempt.review?.version??0)
}
export async function writeAssignment(ctx:TemplateContext,room:CourseWorkspace,view:Projection,change:Change){
 const request=assignmentRequest(room,view,ctx.session.user.id,change)
 const receipt=assignmentActionResult.parse(await courseRpc(ctx,'course_assignment_action',request))
 if(['save','publish','extend'].includes(request.p_action)&&receipt.id!==request.p_assignment_id)throw new Error('receipt')
 return receipt.id
}
