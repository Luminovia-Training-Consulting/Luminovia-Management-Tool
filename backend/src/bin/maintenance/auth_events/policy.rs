/// Pin the original rules for every state producer, regardless of installer order.
pub(crate) fn verify_activity(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"select (case when encode(sha256(convert_to(pg_get_functiondef('private.admin_audit_actions()'::regprocedure),'UTF8')),'hex')='cf8262c906c870e19b2581f538a61a17b887c5f6953908bb23595f317e96e069'
 and encode(sha256(convert_to(pg_get_functiondef('private.admin_audit_actions_before_broad_coverage()'::regprocedure),'UTF8')),'hex')='43747b18fd78990ffaa2ee6f88e42808a7c34dd862193ea4dd9afc07de14e6d5'
 and encode(sha256(convert_to(pg_get_functiondef('private.admin_audit_actions_before_company_invoice_intake()'::regprocedure),'UTF8')),'hex')='2b366d39a5f3d09876894b94c48112adf1ee4dfd33f2f9c2c547e2485ea65b7b'
 and encode(sha256(convert_to(pg_get_functiondef('private.admin_audit_actions_before_course_preparation_activity()'::regprocedure),'UTF8')),'hex')='f4292f8fefa44ba3603de478f5ad28a249a43e3bd7715c5f2460c99d29a96f1f'
 and encode(sha256(convert_to(pg_get_functiondef('private.admin_audit_actions_before_platform_lms()'::regprocedure),'UTF8')),'hex')='d8beab539575a53bfdf4d8ffd562e399d58db8ea754510a52cb5bf96ed76405d'
 and encode(sha256(convert_to(pg_get_functiondef('private.admin_audit_actions_before_preparation()'::regprocedure),'UTF8')),'hex')='aeb7338011738925a0d515e1adba51c9bd8b3ace9e9714e0dce9d8bc81a5a01a'
 and encode(sha256(convert_to(pg_get_functiondef('private.write_admin_activity(uuid,text,uuid,jsonb)'::regprocedure),'UTF8')),'hex')='e0d761efae1a3885aee8715edf105f48f29be0bd4917adec29c552d781dc5ee6'
 and encode(sha256(convert_to(pg_get_functiondef('private.project_administration_activity(uuid,uuid,text,uuid,jsonb,timestamptz)'::regprocedure),'UTF8')),'hex')='74aa0580547a27935def13ebc043d762e390ea105409877d872a8084059ad290'
 then '{login}' else '' end)::regrole;"#
    )
}

