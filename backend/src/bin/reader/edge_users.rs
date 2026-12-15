//! An export is always self-only, even for qualification verifiers.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "passport_owner",
        r#"select a.id,p.display_name,p.time_zone,d.user_id is not null declared,d.country,d.languages,d.teaching_experience
 from private.profiles_actor a join private.skill_people s on s.id=a.id and s.own
 join public.profiles p on p.id=a.id left join public.profile_details d on d.user_id=a.id
 where a.path='/rpc/own_qualification_passport'"#,
    ),
    Projection::new(
        "passport_topics",
        r#"select t.id,t.label_de,t.label_en,t.archived_at is not null archived,
 l.verified,l.valid_until,l.version record_version,s.evidence_id is not null bound,e.withdrawn_at is not null withdrawn,
 proof.original_name,proof.version,proof.sha256,proof.created_at bound_at
 from private.passport_owner a join private.skill_choices l on l.user_id=a.id
 join public.topics t on t.id=l.topic_id
 left join private.qualification_states s on s.user_id=l.user_id and s.topic_id=l.topic_id
 left join private.qualification_evidence e on e.id=s.evidence_id and e.user_id=a.id and e.topic_id=t.id
 left join lateral(select v.original_name,v.version,v.sha256,e.created_at from public.document_versions v
 join public.documents d on d.id=v.document_id
 where v.id=e.document_version_id and e.withdrawn_at is null and d.owner_id=a.id and d.kind='certificate' and d.scope='personal'
 and d.deleted_at is null and v.status='clean' and v.sha256=e.sha256) proof on true
"#,
    ),
    Projection::new(
        "passport_versions",
        "select x.topic_id,x.version from private.passport_owner a join private.skill_choices l on l.user_id=a.id
 join private.qualification_events x on x.user_id=l.user_id and x.topic_id=l.topic_id and x.action='attest'",
    ),
    Projection::new(
        "passport_attestations",
        r#"select x.topic_id,x.id,x.version,x.created_at,x.basis,x.verified,x.valid_until,
 e.sha256 evidence_sha256,e.withdrawn_at is not null evidence_withdrawn
 from private.passport_owner a join private.skill_choices l on l.user_id=a.id
 join private.qualification_events x on x.user_id=l.user_id and x.topic_id=l.topic_id and x.action='attest'
 left join private.qualification_evidence e on e.id=x.evidence_id and e.user_id=a.id and e.topic_id=l.topic_id"#,
    ),
];
