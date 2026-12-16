//! One statement owns the mutation and its activity rows. The command view
//! still checks authorization. RETURNING emits one event per affected row,
//! including repeated parent keys and excluding conflicts that inserted
//! nothing. Only updates guaranteed to change a business field belong here.
//! The offline installer fingerprints these same static statements.
macro_rules! event {
    ($table:literal, $operation:literal, $key:literal, $filter:literal) => {
        concat!("insert into private.command_business_activity(actor_id,action,resource_id,resource_kind) ",
            "select auth.uid(),'activity.",$table,".",$operation,"',",$key,",'", $table,"' from changed ",$filter)
    };
}

macro_rules! command {
    // Preserve affected-row counts without materializing a response. Use
    // a bound key only when the INSERT view assigns exactly that parameter.
    ($kind:literal,$op:literal,$sql:literal,$key:literal) => {
        concat!(
            "with changed as (",
            $sql,
            " returning ",
            $key,
            " as activity_key) ",
            event!($kind, $op, "activity_key", "")
        )
    };
    // Preserve existing RETURNING columns and apply any activity filter
    // to the event stream alone, never to the command result.
    ($kind:literal,$op:literal,$sql:literal,$key:literal,$filter:literal,$result:literal) => {
        concat!(
            "with changed as (",
            $sql,
            "), recorded as (",
            event!($kind, $op, $key, $filter),
            ") select ",
            $result,
            " from changed"
        )
    };
}

// Reader-only fingerprints preserve the exact expanded commands from beacef5
// during rolling updates. A pin cannot be used as an executable statement.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub(crate) enum Signature {
    Prior(&'static str),
    Statement(&'static str),
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [Signature],
);

macro_rules! activity_entry {
    (declare $name:ident, $kind:literal, $pin:literal) => {
        const _: () = {
            let bytes = $pin.as_bytes();
            assert!(bytes.len() == 64);
            let mut i = 0;
            while i < bytes.len() {
                let b = bytes[i];
                assert!(b.is_ascii_digit() || (b >= b'a' && b <= b'f'));
                i += 1;
            }
        };
    };
    (declare $name:ident, $kind:literal, $op:literal, $($arg:literal),+) => {
        pub(crate) const $name: &str = participant_statement!($name, $kind, $op, $($arg),+);
    };
    (signature $name:ident, $pin:literal) => { Signature::Prior($pin) };
    (signature $name:ident, $op:literal, $($arg:literal),+) => { Signature::Statement($name) };
}

macro_rules! commands {
    ($registry:ident; $(($schema:literal,$kind:literal,$column:literal,$mode:literal) {
        $($name:ident: $first:literal $(,$arg:literal)*;)+
    })+) => {
        $($(activity_entry!(declare $name, $kind, $first $(,$arg)*);)+)+
        #[allow(dead_code)]
        pub(crate) const $registry: &[Hook] = &[
            $((concat!($schema,".",$kind),$column,$mode,
                &[$(activity_entry!(signature $name, $first $(,$arg)*)),+]),)+
        ];
    };
}

include!("business_activity_remaining.rs");

commands! { HOOKS;
    ("private", "teaching_timesheets", "id", "all") {
        UPDATED_TEACHING_TIME: "c9b31ddb22119188060313ede8d98187a56bf654cb0d94242110edb6e37ec3d1";
        CREATED_TEACHING_TIME: "b98b645a999db8acfc19968e575a2e8a523802ac76d94746132aab6cda00c4ed";
        REVIEWED_TEACHING_TIME: "73d897e15b77c5207a58e20d3d16bd61187437d802cbb61e5bc2f4836a60fcdc";
    }
    ("private", "academy_course_instructors", "course_id", "all") {
        CREATED_ACADEMY_STAFF_ALLOCATION: "5cbfb076c1300668302c687671f987f5c39501441778c60324b8f71d6bb38817";
    }
    ("private", "academy_customer_settings", "", "all") {
        CREATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS: "52c5a58f0796a452b1ceb8ad97a6920d859e016b228fd815fe5e0bc38985d06c";
    }
    ("private", "academy_management_delegations", "user_id", "all") {
        UPDATED_ACADEMY_ROLE_DELEGATION: "834ce02a61cb130e4d7329a3a8dd5115a919869860bdca9aacd3eeb1fe9d1fda";
        CREATED_ACADEMY_ROLE_DELEGATION: "69358a0a903ba8908f1e1943973b17a972ae6347fbeb3327c131adb1d3acaf33";
        UPDATED_ACADEMY_ROLE_DELEGATION_2: "35313591c568224820caf663857127b154b8ee0ed553cb9b23efa1f9f424b9b1";
        CREATED_ACADEMY_MANAGE_DELEGATION: "9098a12da9e2bfb35adbe7f0a450b5ec8ffa58b75796f8e5520ea55b3e688cde";
    }
    ("private", "announcement_publications", "revision_id", "all") {
        CREATED_ASSIST_EDIT_PUBLICATIONS: "c0bea44fcd1baf7af3327cb201d6487e32a6ae8f8fabeb0c2aff1997f60429dd";
    }
    ("private", "announcement_revisions", "id", "all") {
        CREATED_ASSIST_EDIT_REVISIONS: "92b972c9b01689aa58e96b4239fe838fadfe64ee36305f6115bf57fdc4b227d4";
    }
    ("private", "assignment_amendments", "id", "all") {
        CREATED_REPLAN_AMENDMENTS: "4b21cdc26114393557ddc52ebf0a7d9800980803b94271240ef37a3a4ba5bf50";
        CREATED_CORRECT_AMENDMENTS: "a0d0764de79ba3229b4aed5a51ff0877d56c4010bb95cd9f7d3fb0079ff195e7";
    }
    ("private", "assignment_change_requests", "id", "all") {
        CREATED_PROPOSAL_SUBMITTED: "3ba4d577370afc6ca2cd253adbd739bc788db22ce9d81e1c475ac1b39d0f943f";
        CREATED_REPLAN_SIBLINGS: "47a483f2191e81bd07c78148dfccb13fc79ce7bd9ee963d89ce35c6d23e27666";
        CREATED_AMEND_REQUESTS: "b67a6cecbb13db6b4ec2884cc14edbeb0018b3ab0251852a102e73b98cdff899";
        CREATED_CORRECT_CHANGES: "7fa7123322a2fe452318cbbba7e115d1e07945ca2e59508c6f54e6111e842db8";
    }
    ("private", "assignment_withdrawals", "id", "all") {
        CREATED_RELEASE_WRITE_ITEMS: "0775cac28f72dfa299211d5ec1183e4d5f51044c7aa3ca2394d939f4f4af7890";
    }
    ("private", "client_course_requests", "id", "all") {
        CREATED_REQUEST_WRITE_SUBMISSIONS: "1ccd6adb93ed405351fc5a82cdf1975a336a82a8cba3c15d55752cb8e2521149";
        CREATED_CREATE_JOB_REQUESTS: "1371bf4abcd4578f9037b2f7417dbf564c1589762434f6a9966101cbf468ea0e";
    }
    ("private", "company_dispatch_settings", "organisation_id", "all") {
        CREATED_CLASS_WRITE_DEFAULTS: "created",
            "insert into private.class_write_defaults(organisation_id,contact_id) values($1::text::uuid,$2::text::uuid)", "organisation_id";
    }
    ("private", "company_participant_memberships", "organisation_id", "all") {
        UPDATED_ACADEMY_ROLE_PARTICIPANT: "8215e023b02a583ba2dfbef82fa047d81dca7a120a8e4bbb71d00598da3bdd88";
        CREATED_ACADEMY_ROLE_PARTICIPANT: "5b627972dc32132f0f003e2111f166bba00c921aa88f0ea4525d29f5141d99ca";
        UPDATED_ACADEMY_ROLE_PARTICIPANT_2: "updated",
            "update private.academy_role_participant set status='removed',removed_at=$3::text::timestamptz,version=$1
                where status='active' and version=$2", "organisation_id";
        CREATED_GRANT_PLACE_MEMBERSHIP: "f159f2e05406398caca124e96160ac944a946a25dd2079b27e25492c07b054cf";
        CREATED_PARTICIPANT_INVITE_MEMBERSHIP: "390a3e6086493d22bd27c1fae61ca53c192c40047d38e07badd81e695c422b3a";
    }
    ("private", "company_premium_settings", "organisation_id", "all") {
        CREATED_CATALOGUE_LMS_SETTINGS: "9aa59152aa67c88fd134d84599e793ac7f06d1c20a692672ddd93ea0a1188a3d";
    }
    ("private", "course_class_assignments", "course_id", "all") {
        CREATED_PLACEMENT_WRITE_ASSIGNMENT: "53b09cce4da3a83a2178b7317fe9580ee1185d989931e3ed9b60e2c8617e5aeb";
    }
    ("private", "course_classes", "id", "all") {
        CREATED_CLASS_WRITE_CLASSES: "created",
            "insert into private.class_write_classes(organisation_id,name,meeting_url) values($1::text::uuid,$2,$3)", "id";
        CREATED_PLACEMENT_WRITE_CLASSES: "f2112a49612c163e63fb7155a5a2846c8476db0947ec51390cf924b48787e0db";
    }
    ("private", "course_completion_records", "run_id", "all") {
        UPDATED_WS_EDIT_CERT: "0f795df00a66117ecece7023c2a8c7319355954ca236536ca9a4e8f5e133b3dc";
        CREATED_WS_EDIT_CERT: "66adc53a6d3cccf7a995909fcd3adb3865e52bbb7d1be0a53b44453b487647d6";
    }
    ("private", "course_exam_settings", "run_id", "all") {
        CREATED_EXAM_LOCK_SETTINGS: "92f786b09672ab10d1ff5c39fd87174d7e594b2f4ca45e2891708d02661e0256";
        CREATED_TIMED_SCHEDULE_SETTINGS: "17f7cf9b9347e1920027c00aabee5f8d8dee152ee1836534935fe444e140bed0";
        CREATED_TIMED_WITHOUT_SETTINGS: "9811d59c86cf0618d4eeb85ff646947ca15da523c5b1e3fb9d3e49d9e127c830";
        CREATED_EDIT_EXAM: "0ae9bca9c59c730041f0aafbb5a3bf981d3c33ca36e09fd1d550dc5be8e6d00a";
        CREATED_IMPORT_EXAMS: "created",
            "insert into private.import_exams(run_id,required,updated_by) values($1::text::uuid,true,auth.uid())", "$1::text::uuid";
    }
    ("private", "course_submission_settings", "run_id", "all") {
        CREATED_CW_SETTINGS_INTAKE: "1c8244f82e8d7f20a77ff6e7f9486b1f3b0698c0540326a267acaa96eeb13c7a";
    }
    ("private", "course_submissions", "run_id", "all") {
        CREATED_UPLOAD_NEW_SUBMISSION: "d34341bec0cbda0478fc9564cb74a73a308c7ed6c37f254aedd9f521d0721b09";
    }
    ("private", "course_timed_exams", "run_id", "all") {
        UPDATED_TIMED_GRADE_EXAM: "6b820df995a35a0cbdf0c7f55f7f40509d2acf9e32991e84138937ff0018a0d5";
        CREATED_TIMED_SCHEDULE_EXAM: "2d85b3a171431bfe59137daf3a339e075434300e2569860b61b4b746b204d8c1";
    }
    ("private", "course_workspace_settings", "run_id", "all") {
        CREATED_OPERATIONAL_WORKSPACE: "created",
            "insert into private.operational_workspace(run_id,contact_id,version) values($1::text::uuid,$2::text::uuid,1)", "$1::text::uuid";
        CREATED_CALENDAR_WORKSPACE: "created",
            "insert into private.calendar_workspace(run_id,contact_id,version) values($1::text::uuid,$2::text::uuid,1)", "$1::text::uuid";
        CREATED_WS_EDIT_SETTINGS: "created",
            "insert into private.ws_edit_settings(run_id) select $1::text::uuid where not exists(select from private.ws_edit_settings)", "run_id";
        UPDATED_WS_EDIT_SETTINGS: "updated",
            "update private.ws_edit_settings set contact_id=$1::text::uuid,version=$3 where version=$2 returning version,run_id,contact_id", "run_id", "", "version";
    }
    ("private", "job_briefings", "job_id", "all") {
        CREATED_DISPATCH_WRITE_BRIEF: "d1ee74d06e89081b37e7023a7b4abcff868e4ffa0e8f775c5f19cde593ae692d";
    }
    ("private", "job_dispatch", "job_id", "all") {
        CREATED_DISPATCH_WRITE_DETAILS: "8ba1464034cb9cc649bb4e0f3103085b79c9d3b927e0b28097bfd33440f704cd";
    }
    ("private", "job_substitutions", "id", "all") {
        CREATED_HANDOFF_WRITE_NEW: "32288d44f310e4a8ead31065899df4b14d1dfed6b55ed45e2edd41588566f1cf";
    }
    ("private", "portal_announcements", "id", "all") {
        UPDATED_ASSIST_EDIT_NOTICES: "updated",
            "update private.assist_edit_notices set published_revision_id=$1::text::uuid,version=$3,updated_at=$5::text::timestamptz where id=$2::text::uuid and version=$4", "id";
        CREATED_ASSIST_EDIT_NOTICES: "created",
            "insert into private.assist_edit_notices(created_by) values(auth.uid()) returning id::text", "id::uuid", "", "*";
    }
    ("private", "qualification_states", "user_id", "all") {
        CREATED_SKILL_WRITE_STATE: "820e6dd775a29f46827ecfc8ef4eadef02d58066871518f52cdb0b3e925e5585";
    }
    ("private", "support_messages", "ticket_id", "all") {
        CREATED_ASSIST_UPDATE_MESSAGES: "created",
            "insert into private.assist_update_messages(ticket_id,author_id,body,internal) values($1::text::uuid,auth.uid(),$2,$3)", "$1::text::uuid";
    }
    ("private", "support_tickets", "id", "all") {
        CREATED_ASSIST_WRITE_TICKETS: "created",
            "insert into private.assist_write_tickets(requester_id,title,description,category,course_run_id,claim_id,organisation_id)
 values(auth.uid(),$1,$2,$3,$4::text::uuid,$5::text::uuid,$6::text::uuid) returning id::text", "id::uuid", "", "*";
        UPDATED_ASSIST_UPDATE_TICKET: "updated",
            "update private.assist_update_ticket set version=$2,updated_at=$4::text::timestamptz where id=$1::text::uuid and version=$3", "id";
    }
    ("private", "work_task_templates", "id", "shared_template") {
        UPDATED_PLAN_OPS_WORKFLOW: "f7bb76b4edce95ebfb88104f6ffe428711a7b2f50c71adef703f6c16299e9882";
        CREATED_PLAN_OPS_WORKFLOW: "06d80f6e62f5daac08d5f5f966214524d03f51e11d40ca7e214148d42c7ddbaf";
    }
    ("public", "client_organisation_memberships", "organisation_id", "all") {
        CREATED_ACADEMY_ROLE_CLIENT: "941dbcc344a75589196a1a96a665d2612c1b8da6e2934fcc3292c1d04f9f80fc";
        CREATED_GRANT_EDIT_MEMBERSHIPS: "5da427fba72b5d4ff87c9ac4531756d1919cb505725b12f87b980811cd98d0cd";
        CREATED_STAFF_ACCOUNTS_MEMBERSHIPS: "4f08ba17278866bafbca7bd1837af05c6cda5d2b4f66e6b9dda7e97c7eb1bc12";
    }
    ("public", "course_enrolments", "course_run_id", "all") {
        CREATED_ENROL_WRITE_REGISTRATION: "created",
            "insert into private.enrol_write_registration(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version)
         values($1::text::uuid,$2::text::uuid,$3,auth.uid(),$4,$5)", "course_run_id";
        CREATED_PATH_ENROL_COURSES: "created",
            "insert into private.path_enrol_courses(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version)
     values($1::text::uuid,$2::text::uuid,'enrolled',auth.uid(),$3,$4)", "course_run_id";
    }
    ("public", "course_sessions", "id", "all") {
        DELETED_ACADEMY_SCHEDULE_SLOTS: "3d21542493e14e8b2a1be76f44e678a9d4976b17aa40406b06bc7687c6dad042";
        CREATED_ACADEMY_SCHEDULE_SLOTS: "50e218c135d4a37ae8848cb76a81821b643beb5ac9f1bb211f98ca31a6002a41";
        DELETED_REPLAN_COURSES: "a027e9a6918928cbf735cbf828170dc1ab5c68ff32330ce0bcbe09d01bc014f1";
        CREATED_REPLAN_COURSES: "7a4bfcb876c3bb0cddf93f8876cee4daceb0758434e858c90bcfd1611920e778";
        DELETED_CORRECT_COURSES: "ac9869cfb94aed6b3232f69b96fb60f12d2952dd89d2779549ef0a5b5bef630c";
        CREATED_CORRECT_COURSES: "f23d66e9fba47de0bad153bf95a472944a1e1b984652fd57e0246b5d0e95c713";
        CREATED_CREATE_JOB_COURSES: "53a7c69f417eb34b5e8c44368ad66de1ed2effd66c14e08974dd8a4eb190c6eb";
        DELETED_LIFECYCLE_COURSE_SLOTS: "6bb5ee596608498a8ec4b5eee044aac48e250dc6b5c335e30cf344d1604fb2cb";
        CREATED_BLOCK_LOAD_TIMES: "1d6052962cbd5ca4fedc580b20526c31859d868b02a5b14358a94211dd55016e";
        CREATED_IMPORT_SESSIONS: "created",
            "insert into private.import_sessions(course_run_id,starts_at,ends_at)
            select $1::text::uuid,a::timestamptz,b::timestamptz from unnest($2::text[],$3::text[]) as t(a,b)", "id";
    }
    ("public", "course_templates", "id", "all") {
        CREATED_CREATOR_COPY_TEMPLATES: "created",
            "insert into private.creator_copy_templates(id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required)
 select $3::text::uuid,$2,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required from private.creator_copy_templates where id=$1::text::uuid returning id::text", "id::uuid", "", "*";
        CREATED_COPY_WRITE_TEMPLATES: "e4d2889cde883e47f865eb5e83ac36c451e99d8c4e49c44ec99bb1f0bc697512";
        CREATED_COPY_WRITE_TEMPLATES_2: "69b32c8c52556cc473b7566fb4c22847f67443b733779282d0c18f8e29039582";
        CREATED_CREATE_JOB_TEMPLATES: "4fd2a263f51f606e41818bce017525cb717e9b650d18419fcb630480e71820f1";
        CREATED_BLOCK_LOAD_TEMPLATES: "95acb7a9843c6ea44333d2a6678bd0d51c2c68149509fbc394bded3bbfbb66a8";
        CREATED_EDIT_TEMPLATE: "28ca216607fbc7e98bb8bc3fe7b62acb4c9c2d42c63f80875be60ddeabe4c81d";
        CREATED_IMPORT_TEMPLATES: "created",
            "insert into private.import_templates
            (title,description,syllabus,prerequisites,owner_organisation_id,exam_required)
            values($1,$2,$3,$4,$5::text::uuid,$6) returning id::text", "id::uuid", "", "*";
    }
    ("public", "documents", "id", "job_material") {
        CREATED_RESERVATION_WRITE_DOCUMENT: "created",
            "insert into private.reservation_write_document(id,owner_id,uploaded_by,scope,kind,room_id,job_id,
          original_name,mime_type,size_bytes,client_id,message_only)
          values($1::text::uuid,$2::text::uuid,auth.uid(),$3,$4,$5::text::uuid,$6::text::uuid,$7,$8,$9,$10::text::uuid,$11) returning id,kind,scope", "id::uuid", "where kind='material' and scope in ('job_before','job_after')", "id";
    }
    ("public", "forum_posts", "id", "all") {
        CREATED_FORUM_NEW_POST: "6896cd6fb0083f363c0f1ebf602751641d1cb4845cea71a26f0fa58ff2ccb436";
        UPDATED_FORUM_EDIT_POST: "3f3452d3cafef57b1545e67f79097ebb54def447a6d3c1c41b8bfe912eb2c078";
        UPDATED_FORUM_EDIT_TOMBSTONE: "a1eecd46066935e66f422be39ee5d03acecd6a893eb3be45273cfa598863d384";
    }
    ("public", "forum_threads", "id", "all") {
        CREATED_FORUM_NEW_THREAD: "e2999d31e663ca72830c127ed56870a768eb3c2ca38fdd56f269992c81cbad2d";
        UPDATED_FORUM_EDIT_METADATA: "9efd106a7f8cbd1ce879375b762ed691388b33f354e5e1c77d308eee200fbebd";
    }
    ("public", "global_events", "id", "all") {
        CREATED_PLANNER_WRITE_GLOBAL: "d9ba55f07d49da167a41f811d6ed0a2c59ef326bdb19fafcda0897b7b284fa39";
    }
    ("public", "invoice_items", "invoice_id", "all") {
        CREATED_SUBMISSION_WRITE_ITEMS: "created",
            "insert into private.submission_write_items(invoice_id,claim_id,amendment_id,interim)
 select $1::text::uuid,x.claim::uuid,x.amendment::uuid,x.interim from unnest($2::text[],$3::text[],$4::boolean[]) as x(claim,amendment,interim)", "$1::text::uuid";
    }
    ("public", "invoices", "id", "all") {
        CREATED_SUBMISSION_WRITE_INVOICE: "b596807cd5ad689067b3b56c838ff3db1ba7327249d069d017fc915e3f64de8f";
    }
    ("public", "job_claims", "id", "all") {
        CREATED_ACADEMY_STAFF_CLAIM: "created",
            "insert into private.academy_staff_claim(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,
        rate_unit,terms,terms_version)
        select $1::text::uuid,position_id,instructor_id,request_id,0,0,'EUR','fixed_total','Academy course allocation',1
        from private.academy_staff_target", "id";
        CREATED_ALLOCATE_CLAIMS: "created",
            "insert into private.allocate_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4::text::numeric,$5::text::numeric,$6,$7,$8,$9,$10::text::uuid) returning id::text", "id::uuid", "", "*";
        CREATED_PLAN_CAT_CLAIMS: "created",
            "insert into private.plan_cat_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
        values($1::text::uuid,$2::text::uuid,$3::text::uuid,0,0,'EUR','fixed_total',$4,$5) returning id::text", "id::uuid", "", "*";
        CREATED_IMPORT_CLAIMS: "created",
            "insert into private.import_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,
            rate_unit,terms,terms_version,contract_id)
            select id,$1::text::uuid,$2::text::uuid,0,0,'EUR','fixed_total',terms,terms_version,$3::text::uuid
            from private.import_jobs where id=$4::text::uuid returning id::text", "id::uuid", "", "*";
    }
    ("public", "job_sessions", "id", "all") {
        DELETED_REPLAN_OFFERS: "c062bbc6e1b1ef2aa6f3a36fb8bf65b1967dc5567dab5933fbabbab861de1227";
        CREATED_REPLAN_OFFERS: "4cc9daba500afbfc4985e1a4835ce3a1cd26fe9b42566eedc7029c159bb9cd87";
        DELETED_REPLAN_OFFERS_2: "59cd0a3b07f06f87ad0e3b022772347c756b2245f4217ceb776b4a98d6dd0875";
        CREATED_REPLAN_OFFERS_2: "a5bfaaaaba001e592fed56b96a667605a486148ca22cf05a5104ef12a6560045";
        DELETED_LIFECYCLE_SLOTS: "b805a0f1ee01824a6d77375eef34f360e25a7333b1c89f8a694a07f078216934";
        CREATED_LIFECYCLE_SLOTS: "5fd73d4ce2fe514edbdfe57add86918ac688e8e00b4f90a2ecf815af6d70e978";
        CREATED_LIFECYCLE_SLOTS_2: "1e5e9ccea1cea19d5c3680704e779e143c4b1c0a83a46834fa90162872eb0ea3";
        DELETED_LIFECYCLE_SLOTS_2: "e4fe4ce3a558a65397113fe647a1362812a7e69106c5e60bea6ec288c1a25b8e";
        CREATED_LIFECYCLE_SLOTS_3: "66eab5422a6ed9077d664b963e1e45f0a38b57b2c2e3de51305b4667238fdc72";
    }
    ("public", "jobs", "id", "all") {
        CREATED_ACADEMY_STAFF_POSITION: "created",
            "insert into private.academy_staff_position(id,course_run_id,title,customer_name,delivery_type,
        location,time_zone,status,capacity,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by)
        select $1::text::uuid,id,title,company_name,delivery_type,venue,time_zone,
            'filled',1,0,'EUR','fixed_total',0,'Academy course allocation',false,actor_id
        from private.academy_staff_target", "id";
        CREATED_CREATE_JOB_JOBS: "created",
            "insert into private.create_job_jobs(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,claim_deadline,created_by,capacity,capacity_basis,company_internal)
 values($1::text::uuid,$2,$3,$4,$5,$6,$7,'draft',$8::text::numeric,$9,$10,$11::text::numeric,$12,$13,$14::text::timestamptz,auth.uid(),1,$15,$16) returning id::text", "id::uuid", "", "*";
        CREATED_LIFECYCLE_NEW_OFFER: "created",
            "insert into private.lifecycle_new_offer(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,capacity,capacity_basis,company_internal)
 select $2::text::uuid,$3,description,customer_name,delivery_type,location,time_zone,'draft',amount,currency,rate_unit,total_amount,terms,requires_contract,auth.uid(),1,capacity_basis,company_internal from private.lifecycle_offer where id=$1::text::uuid returning id::text", "id::uuid", "", "*";
        CREATED_SICK_NEW: "created",
            "insert into private.sick_new(id,course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,capacity,capacity_basis,amount,total_amount,currency,rate_unit,terms,requires_contract,created_by,urgent_reopened_at,company_internal)
 select $1::text::uuid,j.course_run_id,j.title,j.description,j.customer_name,j.delivery_type,j.location,j.time_zone,'published',1,'single_position',$2::text::numeric,$3::text::numeric,c.currency,c.rate_unit,c.terms,j.requires_contract,null,$4::text::timestamptz,j.company_internal from private.sick_source j cross join private.sick_claim c", "$1::text::uuid";
        CREATED_PLAN_CAT_RECORDS: "created",
            "insert into private.plan_cat_records(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,company_internal)
        values($1::text::uuid,$2,$3,$4,$5,$6,$7,'filled',0,'EUR','fixed_total',0,$8,false,auth.uid(),true) returning id::text,terms_version", "id::uuid", "", "*";
        CREATED_BLOCK_LOAD_JOBS: "created",
            "insert into private.block_load_jobs(course_run_id,title,description,customer_name,delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,terms,requires_contract,created_by) values($1::text::uuid,$2,'','Luminovia Management','online','Europe/Berlin','draft',0,0,'EUR','fixed_total','',true,auth.uid()) returning id::text", "id::uuid", "", "*";
        CREATED_IMPORT_JOBS: "created",
            "insert into private.import_jobs(course_run_id,title,description,customer_name,
            delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,company_internal,claim_deadline)
            values($1::text::uuid,$2,$3,$4,$5,$6,$7,'filled',0,'EUR','fixed_total',0,$8,false,auth.uid(),true,$9::text::timestamptz) returning id::text", "id::uuid", "", "*";
    }
    ("public", "knowledge_categories", "id", "all") {
        CREATED_KNOWLEDGE_WRITE_CATEGORIES: "dd75fa8e9cb87313b39c59885b14a90034b7c30e1bbea09297e659684976a2b3";
    }
    ("public", "organisation_contacts", "id", "all") {
        CREATED_CLASS_WRITE_CONTACTS: "72ea7976b4f76a5d730d563bd8b9da4bb6ea36635e1787f9943abfef9ff90633";
        CREATED_CATALOGUE_ORG_CONTACTS: "f277d2897c1175bfe547cfafd3882aad209aff5fa5e262563e1185fbb4fe1dea";
    }
    ("public", "organisation_private_details", "organisation_id", "all") {
        CREATED_CATALOGUE_ORG_NOTES: "23df445c50fa8232ac277157fe522503e5dd85bcd45de263f662ecb38530754d";
        CREATED_ORGANISATION_CREATE_DETAILS: "e28b3ef8d99d21423cd1e56eecec074a6f836a43ebbebd6e03cb1a709972bb91";
    }
    ("public", "organisations", "id", "all") {
        CREATED_ACADEMY_CREATE_ORGANISATION: "created",
            "insert into private.academy_create_organisation(name,time_zone) values($1,$2)
         returning id::text,name,time_zone", "id::uuid", "", "*";
        CREATED_CATALOGUE_ORG_COMPANY: "created",
            "insert into private.catalogue_org_company(id,name,country,time_zone,industry,city,tags,archived_at) values($1::text::uuid,$2,$3,$4,$5,$6,$7,$8::text::timestamptz)", "id";
        CREATED_CREATE_JOB_COMPANIES: "created",
            "insert into private.create_job_companies(name,time_zone) values($1,$2) returning id::text", "id::uuid", "", "*";
        CREATED_ORGANISATION_CREATE_ORG: "created",
            "insert into private.organisation_create_org(id,name,country,time_zone,industry,city,tags,archived_at)
        values($1::text::uuid,$2,null,'Europe/Berlin','','','{}'::text[],null)", "$1::text::uuid";
    }
    ("public", "topics", "id", "all") {
        CREATED_KNOWLEDGE_WRITE_TOPICS: "created",
            "insert into private.knowledge_write_topics(id,label_de,label_en,kind,parent_id,aliases,description_de,description_en)
 values($8::text::uuid,$1,$2,$3,$4::text::uuid,$5,$6,$7) returning id::text", "id::uuid", "", "*";
    }
    ("public", "user_roles", "user_id", "all") {
        CREATED_ACADEMY_MANAGE_MANAGEMENT_ROLE: "created",
            "insert into private.academy_manage_management_role(user_id,role) values($1::text::uuid,'management')", "user_id";
        DELETED_ACADEMY_MANAGE_MANAGEMENT_ROLE: "deleted",
            "delete from private.academy_manage_management_role where user_id=$1::text::uuid", "user_id";
        CREATED_ACADEMY_ROLE_ASSIGNMENT: "created",
            "insert into private.academy_role_assignment(user_id,role)
        select id,role from private.academy_role_target on conflict do nothing", "user_id";
        DELETED_ACADEMY_ROLE_ASSIGNMENT: "deleted",
            "delete from private.academy_role_assignment", "user_id";
    }
    ("public", "wiki_pages", "id", "all") {
        CREATED_WIKI_AUTHOR_CREATE: "374b1ec7071feb1fff0675a2c44b0b616bea9fafacff95a25073dcf8b8857f81";
    }
}
