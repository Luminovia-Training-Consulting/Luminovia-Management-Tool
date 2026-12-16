// Compiled in both the API and the offline installer. For PG17 UPDATE
// RETURNING exposes the final row, while an ordinary read of the very same
// restricted view in that statement sees its pre-update snapshot. The Rust
// registry fixes the table, key, action, original result projection and the
// columns available for comparing each row. Neither snapshot leaves the DB.
// Mutations needing this comparison run at SERIALIZABLE isolation
// or already hold the reservation allocator’s document lock.
macro_rules! revised {
    ($table:literal,$key:literal,$view:literal,$pk:literal,$write:literal,$result:literal,$filter:literal,$operation:literal) => {
        concat!(
            "with changed as (",$write,"), recorded as (",
            "insert into private.command_business_activity(actor_id,action,resource_id,resource_kind) ",
            "select auth.uid(),'activity.",$table,".'||",$operation,",",$key,",'", $table,"' ",
            "from changed c left join private.",$view," previous using (",$pk,") ",
            "where (to_jsonb(c)-array['updated_at','last_seen_at']) is distinct from ",
            "(to_jsonb(previous)-array['updated_at','last_seen_at']) ",$filter,
            ") select ",$result," from changed"
        )
    };
}

// Keep the original result and count when the operation is an upsert.
// Both the INSERT path and the UPDATE path have the same key.
macro_rules! guarded {
    ($kind:literal,$op:literal,$sql:literal,$key:literal) => {
        command!($kind, $op, $sql, $key)
    };
    ($kind:literal,$op:literal,$sql:literal,$key:literal,$filter:literal,$result:literal) => {
        command!($kind, $op, $sql, $key, $filter, $result)
    };
    ($kind:literal,$op:literal,$sql:literal,$key:literal,$view:literal,$pk:literal,$projection:literal,$filter:literal) => {
        revised!($kind, $key, $view, $pk, $sql, $projection, $filter, $op)
    };
}

include!("participant_activity_sql.rs");

commands! { ADDITIONAL;
    ("private", "academy_course_instructors", "course_id", "all") {
        REVIEWED_UPDATED_ACADEMY_STAFF_ALLOCATION: "2833c6623d57badfdd8b78a892829119e67b8589332b8e022586b3dbcc3a8cd9";
    }
    ("private", "academy_customer_settings", "", "all") {
        REVIEWED_UPDATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS: "57ed26f7e6dc054078a9bfb4b54cf05170c551d3fab543b6ea01833d08d7d90b";
    }
    ("private", "assignment_change_requests", "id", "all") {
        REVIEWED_UPDATED_PROPOSAL_REVIEW: "6c8a586de19d522034346b4fa20a214f29866c8bdf80353ef1d7e9945094d10b";
        REVIEWED_UPDATED_CONSENT_REQUESTS: "610978b1a3860ba932f1c591cb6c90fa42fa0adf9667c9421fbe7b600170a310";
        REVIEWED_UPDATED_CONSENT_REQUESTS_2: "238a0bc907e655b40bd1f3dc932a8637277b43dcb4fa2ef195f1e50807135135";
        REVIEWED_UPDATED_AMEND_REQUESTS: "b405d5a95f772e4e1eb13c6fec38ace4b9d727f059e6e519ef064af983887a21";
        REVIEWED_UPDATED_CORRECT_CHANGES: "555c3f0b90d1b3e7f107b2fe14d350f3f1a284f00f449b8a29ec014330e6622c";
    }
    ("private", "assignment_withdrawals", "id", "all") {
        REVIEWED_UPDATED_RELEASE_WRITE_ITEMS: "51c116c8532469c163d17fe00177dec51c69fec97e9466c6e6ed23ddea7106a7";
        REVIEWED_UPDATED_RELEASE_WRITE_ITEMS_2: "6100d295c871e2f690b6b26e0f1dff0c8f02290cf67e20aca9bb0c48a90234e2";
    }
    ("private", "client_course_requests", "id", "all") {
        REVIEWED_UPDATED_REQUEST_WRITE_REQUESTS: "updated",
            "update private.request_write_requests set status='cancelled' where id=$1::text::uuid and status='submitted' and job_id is null", "id";
        REVIEWED_UPDATED_REQUEST_WRITE_PUBLICATION: "updated",
            "update private.request_write_publication set status='published',job_id=$1::text::uuid,published_platform_percent=$2::text::numeric,publication_options=$3::text::jsonb where id=$4::text::uuid and status='submitted' and job_id is null", "id";
        REVIEWED_UPDATED_ORDER_IMPORT_OFFER: "e0cd4b0459a978bf48807162089e13d9fd6842952e2c2e59a61d115572b8cbd7";
        REVIEWED_UPDATED_CREATE_JOB_REQUESTS: "updated",
            "update private.create_job_requests set job_id=$2::text::uuid,status='published',published_platform_percent=$3::text::numeric,publication_options=$4::text::jsonb where id=$1::text::uuid and status='submitted'", "id";
    }
    ("private", "company_dispatch_settings", "organisation_id", "all") {
        REVIEWED_UPDATED_CLASS_WRITE_DEFAULTS: "'updated'",
            "update private.class_write_defaults set contact_id=$1::text::uuid where organisation_id=$2::text::uuid returning *", "c.organisation_id", "class_write_defaults", "organisation_id", "organisation_id", "";
    }
    ("private", "company_lecturers", "organisation_id", "all") {
        REVIEWED_DELETED_ROSTER_REMOVE: "437dae15e85c02d7d8ee77ed6cb04ebc6b0dafe90627e43cc507fb125d90f4cf";
        REVIEWED_CREATED_ROSTER_ADD: "8daa44d3e138163be4f841f98a556d1e066c36cdab6b8b94bd95ffcefb49f8d4";
    }
    ("private", "company_participant_memberships", "organisation_id", "all") {
        REVIEWED_UPDATED_GRANT_PLACE_MEMBERSHIP: "5e992e398bdf881868ac56e71c762fa32ed6209e0130e471b711836de9f58afb";
        REVIEWED_UPDATED_GRANT_PLACE_MEMBERSHIP_2: "a8518f3eeb68af5be19d838793fdef03b766412b48e89376daa2d0ca471971f3";
        REVIEWED_UPDATED_PARTICIPANT_CLASS_MEMBERSHIP: "updated",
            "update private.act_participant_class_membership set version=$1,class_id=$2::text::uuid where version=$3", "organisation_id";
        REVIEWED_UPDATED_PARTICIPANT_INVITE_MEMBERSHIP: "bf16589c1d63f10d458df47bec0a3a67140b2ec306ae2a9a3bc3b2803ac2083c";
        REVIEWED_UPDATED_PARTICIPANT_CHANGE_MEMBERSHIP: "d2222baefb6f2e2cfd16f7929866c97d81361ffd9ce1da58e8b59f3ab8f1169f";
        REVIEWED_UPDATED_PARTICIPANT_CHANGE_MEMBERSHIP_2: "updated",
            "update private.participant_change_membership set status='removed',removed_at=$3::text::timestamptz,version=$1 where version=$2", "organisation_id";
        REVIEWED_UPDATED_PARTICIPANT_EDIT_MEMBERSHIP: "f8ffde9d0f277386ae9750914ad17604e737f0176da45c768fcd7a258bb14e65";
    }
    ("private", "company_premium_settings", "organisation_id", "all") {
        REVIEWED_UPDATED_CATALOGUE_LMS_ENTITLED: "d2ade5ff362b3a55ec5b26f9d50b36d5c3d2768d8c39daaa7a358fea8fe50b6d";
        REVIEWED_UPDATED_CATALOGUE_LMS_SETTINGS: "ee90b8e9fd8a4444c8652a3f99016a5237c126a3043b7e73bdcc2c4e8cea99f2";
        REVIEWED_UPDATED_CATALOGUE_LMS_ENTITLED_2: "ae6a359e61e9d7422e35bfe0fd1fcf7cd764f62280f25e89bcd987d84ca33574";
    }
    ("private", "course_class_assignments", "course_id", "all") {
        REVIEWED_UPDATED_PLACEMENT_WRITE_ASSIGNMENT: "3462e42f1e13af2aa3b80b77a5d26414331a61d5910fd32ef6a4067660aab90d";
    }
    ("private", "course_classes", "id", "all") {
        REVIEWED_UPDATED_CLASS_WRITE_CLASSES: "800d2134781a80c872bc5ca4b51933dfb8e8b3eeb47d4423c6951a4c32083dc9";
    }
    ("private", "course_exam_settings", "run_id", "all") {
        REVIEWED_UPDATED_EXAM_LOCK_SETTINGS: "'updated'",
            "update private.exam_lock_settings set required=$2,version=$3,updated_by=auth.uid(),updated_at=$4::text::timestamptz where run_id=$1::text::uuid returning *", "c.run_id", "exam_lock_settings", "run_id", "1", "";
        REVIEWED_UPDATED_TIMED_SCHEDULE_SETTINGS: "'updated'",
            "update private.timed_schedule_settings set required=true,version=$1,updated_by=auth.uid(),
 updated_at=$2::text::timestamptz,allow_untimed_papers=false returning *", "c.run_id", "timed_schedule_settings", "run_id", "1", "";
        REVIEWED_UPDATED_TIMED_WITHOUT_SETTINGS: "7192f90fcf1a6ff5f88464ce7c56101e8c324062a05d167e4f5901727684a828";
    }
    ("private", "course_submission_settings", "run_id", "all") {
        REVIEWED_UPDATED_CW_SETTINGS_INTAKE: "4be95b9464d16b83c2d19b1d209a8d924f7fb09febbcfb2b1d31f671722a1280";
    }
    ("private", "course_submissions", "run_id", "all") {
        REVIEWED_UPDATED_CW_REMOVE_FILE: "'updated'",
            "update private.act_cw_remove_file set withdrawn_at=$1::text::timestamptz where withdrawn_at is null returning *", "c.run_id", "act_cw_remove_file", "version_id", "1", "";
    }
    ("private", "course_timed_exams", "run_id", "all") {
        REVIEWED_UPDATED_TIMED_GRADE_EXAM: "3349dfb10647d40204ba2247e23f71a3f4690d9986efeb1ad200d83ea66102aa";
        REVIEWED_UPDATED_TIMED_SCHEDULE_EXAM: "e3965efd79b59493551663b38f07b7d4c561869a4ae31a8bad7ab051f3465ec0";
    }
    ("private", "global_event_invitations", "event_id", "all") {
        REVIEWED_UPDATED_INVITE_EDIT: "5404553377282936d3bdf9b6cc1afeb96c0d475f0106c7f8a4b725ea8be1f616";
        REVIEWED_UPDATED_INVITE_EDIT_2: "87f05230b3ae8000c50ae0bbda78fcc1793deb195d6736301a96a3128d5300c2";
        REVIEWED_CREATED_INVITE_EDIT: "57904a976bb468ee02b9d34ce17194d9db92f8b68abb58c05d52c93ce0d31473";
        REVIEWED_UPDATED_INVITE_REPLY: "20e5fa5c2b08afbd23cc56091ff2db3d69ac01870faf40a2467cca31db0afbc1";
    }
    ("private", "job_briefings", "job_id", "all") {
        REVIEWED_UPDATED_DISPATCH_WRITE_BRIEF: "bc00e3a3e08f337f46000b3546b900bcb6b94b00c77b056ff9152370053c9822";
    }
    ("private", "job_dispatch", "job_id", "all") {
        REVIEWED_UPDATED_DISPATCH_WRITE_DETAILS: "892dacfa174f60a11bb4b74c152b8781de391a8398619fdc25f92a88f2744dc0";
    }
    ("private", "job_substitutions", "id", "all") {
        REVIEWED_UPDATED_HANDOFF_CLOSE_PENDING: "fd71d05e8f325f0c8109ceed342dc73c2d1b9dac1b7b508332d1af49e33ce076";
        REVIEWED_UPDATED_HANDOFF_CLOSE_PENDING_2: "c84d905a53cd296112a4591fd611560ce060366dc37dd5e4d962dbb92852dbed";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS: "020f7b3e27114eebd04752289c5a3102ab0b5fea891b7eec97aae3cc7d27ecea";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_2: "df69204bfb644c0019bde44a77afd6dc1355d47955f39a36f30ae6584b7ecdda";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_3: "f83538b00a02636389f0947429e57135cc993e04105327972f5cdb20073dd724";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_4: "updated",
            "update private.handoff_write_offers set status='accepted',accepted_claim_id=$2::text::uuid,accept_request_id=$3::text::uuid,resolved_at=$4::text::timestamptz where id=$1::text::uuid and status='accepting'", "id";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_5: "647b2e0f13e9cf6c7f8b57a7ba52fb8e836ee22edf239ae38fe50cafc14d4dee";
    }
    ("private", "portal_announcements", "id", "all") {
        REVIEWED_UPDATED_ASSIST_EDIT_NOTICES: "c11cd8ee1f1ffbd41707bd5b8214e54f638415e023957c74b9bfff69351bd969";
        REVIEWED_UPDATED_ASSIST_EDIT_NOTICES_2: "b647a2255d899dce82e70321fc169e7b476653bf219f854f8d4a2662e1c658fe";
        REVIEWED_UPDATED_ASSIST_EDIT_NOTICES_3: "288217c22e4c1847b1ec8969573f1fbfcf3a39997714d91392705eee355acada";
    }
    ("private", "qualification_states", "user_id", "all") {
        REVIEWED_UPDATED_DESELECT_STATE: "f5fd15d4b8dc807de29d3245fd0124cacb2a9ea9177e6eb22d235badba46a1fa";
        REVIEWED_UPDATED_SKILL_WRITE_STATE: "ba66e8ad7e411a702ea3f2734fbd323b2f61cb0558f8e0fc4276f4aa3dbbc557";
    }
    ("private", "replacement_offers", "id", "all") {
        REVIEWED_UPDATED_HANDOFF_CLOSE_MARKET: "f9e95031cbaaa33d246be70bc81c86af6a3aa03433460e44324c90f95e40f85b";
    }
    ("private", "support_tickets", "id", "all") {
        REVIEWED_UPDATED_ASSIST_UPDATE_STATUS: "537b43867445058462225a56646f11a2f252a0a2b5a1cf43a5b7c163f647ccc2";
        REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_2: "2ee18a46b798358e996b9b8e2686838c10db04fec0c9bf55b2cd430e5f4c3b06";
        REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_3: "df061b9faad90d3a5bb32ea4b74c888f44a3e0cf45a1f4aba9c44bfb5b1be326";
        REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_4: "979d017267892b58b43b56899a0645bfead18b0706dac6139c2cbab794d6ac36";
        REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER: "0ea49bfa3e259039c091107377216f478aa7bb9dfe353c498dcbbeb45602100a";
        REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER_2: "e5103aff81adcf01a5f5984d9e9d6e4659889ea3dd5356984a6248e1c1b1ceeb";
        REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER_3: "1e4edf9b99e1d5433f47566e386f8c3c205a2dcaa25b6608873c6e3031a10bf8";
    }
    ("private", "website_enquiries", "id", "all") {
        REVIEWED_UPDATED_INTAKE_WRITE_ROWS: "8a195d2204fc22cf60f90729ae716889102efa4f9d0ac0073a7766b1eac6a4f2";
    }
    ("public", "client_organisation_memberships", "organisation_id", "all") {
        REVIEWED_UPDATED_ACADEMY_ROLE_CLIENT: "56db886dd5c7241a48087b488a90b94e69400a723ea2b0b8144bf7028f28dfe8";
        REVIEWED_UPDATED_ACADEMY_ROLE_CLIENT_2: "767e5cf74838cd119d14ed1c8395a0a5240d4587d2b036eb2732fe6fa91fedfb";
        REVOKE_CLIENT_MEMBERSHIPS: "0f8390237c534c5146acc526ff309d67c3d3d1660c97a553453cdd22ae4b44e8";
        REVIEWED_UPDATED_GRANT_EDIT_MEMBERSHIPS: "159dbc18a6ac3ebc5f4044685c4dff790520b72c00b8ca46f2832667b1dd3ca8";
        REVIEWED_UPDATED_STAFF_ACCOUNTS_MEMBERSHIPS: "178ca4895bc77984df625dab813992c7c2558a12d35617dfa02a2c123602c4bc";
    }
    ("public", "course_enrolments", "course_run_id", "all") {
        REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS: "updated",
            "update private.academy_role_enrolments set status='removed',updated_at=$1::text::timestamptz where status='enrolled'", "course_run_id";
        REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION: "'updated'",
            "update private.enrol_write_registration set status=$1,course_content_version=$2,updated_at=$3::text::timestamptz returning *", "c.course_run_id", "enrol_write_registration", "course_run_id,user_id", "1", "";
        REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2: "updated",
            "update private.enrol_write_registration set status='removed',updated_at=$1::text::timestamptz where status='enrolled'", "course_run_id";
        REVIEWED_UPDATED_MATERIALS_EDIT_ENROLLED: "'updated'",
            "update private.act_materials_edit_enrolled set course_content_version=$2 where user_id=$1::text::uuid returning *", "c.course_run_id", "act_materials_edit_enrolled", "course_run_id,user_id", "1", "";
        REVIEWED_UPDATED_MATERIALS_EDIT_ENROLLED_2: "'updated'",
            "update private.act_materials_edit_enrolled set course_content_version=$1 where course_content_version is null returning *", "c.course_run_id", "act_materials_edit_enrolled", "course_run_id,user_id", "1", "";
        REVIEWED_UPDATED_PARTICIPANT_CHANGE_ENROLMENTS: "updated",
            "update private.participant_change_enrolments set status='removed',updated_at=$1::text::timestamptz where status='enrolled'", "course_run_id";
        REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS: "'updated'",
            "update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,updated_at=$3::text::timestamptz where course_run_id=$1::text::uuid returning *", "c.course_run_id", "participant_assign_enrolments", "course_run_id,user_id", "1", "";
        REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS: "created",
            "insert into private.participant_assign_enrolments(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version)
         values($1::text::uuid,$2::text::uuid,'enrolled',auth.uid(),$3,$4)", "course_run_id";
    }
    ("public", "course_runs", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_PUBLISH_RUN: "'updated'",
            "update private.academy_publish_run set published=true returning *", "c.id", "academy_publish_run", "id", "1", "";
        REVIEWED_UPDATED_ACADEMY_SCHEDULE_RUN: "'updated'",
            "update private.academy_schedule_run set time_zone=$1,delivery_type=$2,venue=$3 returning *", "c.id", "academy_schedule_run", "id", "1", "";
        REVIEWED_UPDATED_CATALOGUE_COURSE_RUNS: "'updated'",
            "update private.catalogue_course_runs set published=$1,archived_at=$2::text::timestamptz where id=$3::text::uuid returning *", "c.id", "catalogue_course_runs", "id", "1", "";
        REVIEWED_CREATED_CALENDAR_NEW_RUN: "created",
            "insert into private.calendar_new_run(template_id,organisation_id,time_zone,delivery_type,published,venue,teaching_language,creation_origin) values($1::text::uuid,$2::text::uuid,$3,$4,false,'',$5,$6) returning id::text", "id::uuid", "", "*";
        REVIEWED_CREATED_CALENDAR_NEW_RUN_2: "created",
            "insert into private.calendar_new_run(template_id,organisation_id,time_zone,delivery_type,venue,published,creation_origin) values($1::text::uuid,$2::text::uuid,$3,$4,$5,false,$6) returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_CATALOGUE_COURSE_MOVE: "'updated'",
            "update private.catalogue_course_move set organisation_id=$2::text::uuid where id=$1::text::uuid returning *", "c.id", "catalogue_course_move", "id", "1", "";
        REVIEWED_UPDATED_CATALOGUE_COURSE_RUNS_2: "'updated'",
            "update private.catalogue_course_runs set venue=$2 where id=$1::text::uuid returning *", "c.id", "catalogue_course_runs", "id", "1", "";
        REVIEWED_UPDATED_REPLAN_RUNS: "d279bd6ad0f1277fed4fc3646feee26331347dc4e65cd82f92825ad0a4e015bb";
        REVIEWED_UPDATED_CORRECT_RUNS: "74a68fa63f45c703306d250cffa6ed672a60231d2fb3903fd5572c47d6fc87ae";
        REVIEWED_CREATED_CREATE_JOB_RUNS: "created",
            "insert into private.create_job_runs(template_id,organisation_id,time_zone,delivery_type,venue,published,own_lecturers_only,creation_origin) values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,$7,$8) returning id::text", "id::uuid", "", "*";
        REVIEWED_CREATED_DUPLICATE_TARGET: "created",
            "insert into private.duplicate_target(template_id,organisation_id,time_zone,delivery_type,venue,published,teaching_language,own_lecturers_only,creation_origin)
 select template_id,organisation_id,time_zone,delivery_type,venue,false,teaching_language,$2,$3 from private.duplicate_source where id=$1::text::uuid returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_LIFECYCLE_RUNS: "'updated'",
            "update private.lifecycle_runs set template_id=coalesce($2::text::uuid,template_id),time_zone=$3,delivery_type=$4 where id=$1::text::uuid returning *", "c.id", "lifecycle_runs", "id", "1", "";
        REVIEWED_UPDATED_LIFECYCLE_RUNS_2: "'updated'",
            "update private.lifecycle_runs set organisation_id=$2::text::uuid where id=$1::text::uuid returning *", "c.id", "lifecycle_runs", "id", "1", "";
        REVIEWED_UPDATED_PLAN_CAT_RUNS: "'updated'",
            "update private.plan_cat_runs set published=true where id=$1::text::uuid returning *", "c.id", "plan_cat_runs", "id", "1", "";
        REVIEWED_CREATED_BLOCK_LOAD_RUNS: "created",
            "insert into private.block_load_runs(template_id,organisation_id,time_zone,creation_origin) values($1::text::uuid,$2::text::uuid,'Europe/Berlin',$3) returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_BLOCK_EDIT_RUNS: "d14b0742533db28aec67c333c35c88fad285388a8b375ba5f0e2efce1fd0cff6";
        REVIEWED_UPDATED_EDIT_RUN: "'updated'",
            "update private.edit_run set template_id=$1::text::uuid,time_zone=$2,delivery_type=$3,venue=$4,
                teaching_language=$5,published=false,archived_at=$6::text::timestamptz where id=$7::text::uuid returning *", "c.id", "edit_run", "id", "1", "";
        REVIEWED_CREATED_EDIT_RUN: "created",
            "insert into private.edit_run(template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,
                published,archived_at,creation_origin) values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,false,$7::text::timestamptz,$8)
                returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_EDIT_RUN_2: "'updated'",
            "update private.edit_run set published=true where id=$1::text::uuid returning *", "c.id", "edit_run", "id", "1", "";
        REVIEWED_CREATED_IMPORT_RUNS: "created",
            "insert into private.import_runs
            (template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,published,creation_origin)
            values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,false,$7) returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_IMPORT_RUNS: "updated",
            "update private.import_runs set published=true where id=$1::text::uuid and not published", "id";
    }
    ("public", "course_sessions", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_SCHEDULE_SLOTS: "b7b07861934fb799e7764394dc2a1c37fed5eda3b7e6cb602e847c838ca7c98e";
        REVIEWED_UPDATED_REPLAN_COURSES: "c18ff197f7ade827601cb250e78bdaaeac9782bc66aa1acf303fa20202902bd7";
        REVIEWED_CREATED_DUPLICATE_TIMES: "created",
            "insert into private.act_duplicate_times(course_run_id,starts_at,ends_at)
 select $2::text::uuid,starts_at,ends_at from private.duplicate_times where course_run_id=$1::text::uuid", "id";
    }
    ("public", "course_templates", "id", "all") {
        REVIEWED_UPDATED_BLOCK_EDIT_TEMPLATES: "f2ecd4331ea1482f42cb509b9cc4dd9bf865732b481453eb373282a36a0a627e";
        REVIEWED_UPDATED_EDIT_TEMPLATE: "'updated'",
            "update private.edit_template set title=$1,description=$2,syllabus=$3,prerequisites=$4,
            owner_organisation_id=$5::text::uuid,exam_required=$6,archived_at=$7::text::timestamptz where id=$8::text::uuid returning *", "c.id", "edit_template", "id", "id::text", "";
    }
    ("public", "documents", "id", "job_material") {
        REVIEWED_UPDATED_RECEIVABLE_CLASSIFY: "'updated'",
            "update private.act_receivable_classify set kind='invoice' where kind='material' returning *", "c.id", "act_receivable_classify", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_FILING_OWNED: "'updated'",
            "update private.act_filing_owned set deleted_at=$1::text::timestamptz where deleted_at is null returning *", "c.id", "act_filing_owned", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_FILING_OWNED_2: "'updated'",
            "update private.act_filing_owned set original_name=$1 where deleted_at is null returning *", "c.id", "act_filing_owned", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_FILING_ARCHIVE: "'updated'",
            "update private.act_filing_archive set deleted_at=$1::text::timestamptz where deleted_at is null returning *", "c.id", "act_filing_archive", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_MATERIAL_RESTORE_FILE: "'updated'",
            "update private.act_material_restore_file set deleted_at=null where deleted_at is not null returning *", "c.id", "act_material_restore_file", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_PLAN_CAT_UPLOADS: "'updated'",
            "update private.act_plan_cat_uploads set scope=$1,job_id=$2::text::uuid
                        where id=$3::text::uuid and current_version_id=$4::text::uuid and scope='personal' returning *", "c.id", "act_plan_cat_uploads", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_RESERVATION_WRITE_DOCUMENT: "'updated'",
            "update private.reservation_write_document set status='quarantined',original_name=$1,mime_type=$2,size_bytes=$3 returning *", "c.id", "reservation_write_document", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_RESERVATION_WRITE_DOCUMENT_2: "5929139d7f92ad365773ed5e5bf03894df4926a926c964ff1a4dd820831c41eb";
        REVIEWED_UPDATED_IMPORT_UPLOADS: "'updated'",
            "update private.act_import_uploads set scope=$1,job_id=$2::text::uuid
                        where id=$3::text::uuid and current_version_id=$4::text::uuid and scope='personal' returning *", "c.id", "act_import_uploads", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
    }
    ("public", "forum_threads", "id", "all") {
        REVIEWED_UPDATED_FORUM_EDIT_CLEANUP: "'updated'",
            "update private.act_forum_edit_cleanup set
        accepted_post_id=$1::text::uuid,updated_at=$2::text::timestamptz returning *", "c.id", "act_forum_edit_cleanup", "id", "1", "";
        REVIEWED_UPDATED_FORUM_MODERATE_THREAD: "'updated'",
            "update private.act_forum_moderate_thread set
        locked=$1,pinned=$2,archived=$3,updated_at=$4::text::timestamptz returning *", "c.id", "act_forum_moderate_thread", "id", "1", "";
        REVIEWED_UPDATED_FORUM_SELECT_ANSWER: "'updated'",
            "update private.act_forum_select_answer set
        accepted_post_id=$1::text::uuid,updated_at=$2::text::timestamptz returning *", "c.id", "act_forum_select_answer", "id", "1", "";
    }
    ("public", "global_events", "id", "all") {
        REVIEWED_UPDATED_PLANNER_WRITE_GLOBAL: "2ead73528899352a462981407f7e43755ac39f6de6d613177877f84fab480ff8";
        REVIEWED_UPDATED_PLANNER_WRITE_GLOBAL_2: "e9309c90fc7a587a9bc5ec47a8429925f84af1c81975c949b94773e1737948f7";
    }
    ("public", "job_claims", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_STAFF_CLAIM: "f3ecf011b2b56914b50e7abd9a13e331f9de10aac9cecb98d56fae05247aab3a";
        REVIEWED_UPDATED_RELEASE_WRITE_CLAIMS: "updated",
            "update private.release_write_claims set status='cancelled' where status='confirmed'", "id";
    }
    ("public", "job_sessions", "id", "all") {
        REVIEWED_CREATED_ACADEMY_ASSIGN_JOB_SESSIONS: "created",
            "insert into private.act_academy_assign_job_sessions(job_id,starts_at,ends_at)
        select $1::text::uuid,starts_at,ends_at from private.academy_staff_slots order by starts_at,id", "id";
        REVIEWED_UPDATED_REPLAN_OFFERS: "127eb541a3c1d821190cb16b3582fd86d65f891403279e213042adca9524ac0b";
        REVIEWED_CREATED_CREATE_JOB_SESSIONS: "created",
            "insert into private.act_create_job_sessions(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,id,starts_at,ends_at from private.create_job_courses where course_run_id=$2::text::uuid", "id";
        REVIEWED_CREATED_SICK_TIMES: "created",
            "insert into private.act_sick_times(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,t.course_session_id,s.starts_at,s.ends_at from private.sick_slots s left join private.sick_session_source t using(starts_at,ends_at) where s.id=any($2::text[]::uuid[])", "id";
        REVIEWED_CREATED_PLAN_CAT_SLOTS: "created",
            "insert into private.act_plan_cat_slots(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,id,starts_at,ends_at from private.plan_cat_sessions", "id";
        REVIEWED_CREATED_BLOCK_LOAD_SLOTS: "created",
            "insert into private.act_block_load_slots(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,id,starts_at,ends_at from private.block_load_times where course_run_id=$2::text::uuid", "id";
        REVIEWED_CREATED_IMPORT_SLOTS: "created",
            "insert into private.act_import_slots(job_id,course_session_id,starts_at,ends_at)
            select $1::text::uuid,id,starts_at,ends_at from private.import_sessions where course_run_id=$2::text::uuid", "id";
    }
    ("public", "jobs", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_STAFF_POSITION: "'updated'",
            "update private.academy_staff_position set status='archived',capacity=$1 returning *", "c.id", "academy_staff_position", "id", "1", "";
        REVIEWED_UPDATED_ALLOCATE_JOBS: "'updated'",
            "update private.allocate_jobs set status=$1,lifecycle_version=$2,capacity=$5 where id=$3::text::uuid and lifecycle_version=$4 returning *", "c.id", "allocate_jobs", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_REPLAN_JOBS: "'updated'",
            "update private.replan_jobs set lifecycle_version=$2,terms_version=$3,capacity=$4 where id=$1::text::uuid returning *", "c.id", "replan_jobs", "id", "1", "";
        REVIEWED_UPDATED_REPLAN_JOBS_2: "'updated'",
            "update private.replan_jobs set lifecycle_version=$2,terms_version=$3,location=$4,description=$5,terms=$6,capacity=$7 where id=$1::text::uuid returning *", "c.id", "replan_jobs", "id", "1", "";
        REVIEWED_UPDATED_REPLAN_JOBS_3: "'updated'",
            "update private.replan_jobs set lifecycle_version=$2,terms_version=$3,location=$4,description=$5,terms=$6,rate_unit=$7,amount=$8::text::numeric,total_amount=$9::text::numeric,capacity=$10 where id=$1::text::uuid returning *", "c.id", "replan_jobs", "id", "1", "";
        REVIEWED_UPDATED_CORRECT_JOBS: "'updated'",
            "update private.correct_jobs set title=$1,description=$2,location=$3,terms=$4,claim_deadline=$5::text::timestamptz,rate_unit=$6,amount=$7::text::numeric,total_amount=$8::text::numeric,terms_version=$9,lifecycle_version=$10,capacity=$11 returning *", "c.id", "correct_jobs", "id", "1", "";
        REVIEWED_UPDATED_CORRECT_JOBS_2: "'updated'",
            "update private.correct_jobs set amount=$1::text::numeric,total_amount=$2::text::numeric,currency=$3,rate_unit=$4,requires_contract=$5,terms_version=$6,lifecycle_version=$7,capacity=$8 returning *", "c.id", "correct_jobs", "id", "1", "";
        REVIEWED_UPDATED_CREATE_JOB_JOBS: "'updated'",
            "update private.create_job_jobs set status=$1,lifecycle_version=$2,capacity=1 where id=$3::text::uuid and status='draft' returning *", "c.id", "create_job_jobs", "id", "1", "";
        REVIEWED_UPDATED_DISPATCH_WRITE_JOBS: "'updated'",
            "update private.dispatch_write_jobs set lifecycle_version=$2,capacity=$4 where id=$1::text::uuid and lifecycle_version=$3 returning *", "c.id", "dispatch_write_jobs", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_LIFECYCLE_OFFER: "'updated'",
            "update private.lifecycle_offer set title=$2,description=$3,customer_name=$4,delivery_type=$5,location=$6,time_zone=$7,terms=$8,
 claim_deadline=$9::text::timestamptz,terms_version=$10,lifecycle_version=$11,capacity=$12 where id=$1::text::uuid returning *", "c.id", "lifecycle_offer", "id", "1", "";
        REVIEWED_UPDATED_LIFECYCLE_OFFER_2: "'updated'",
            "update private.lifecycle_offer set status=$2,claim_deadline=$3::text::timestamptz,lifecycle_version=$4,capacity=$5 where id=$1::text::uuid returning *", "c.id", "lifecycle_offer", "id", "1", "";
        REVIEWED_UPDATED_LIFECYCLE_OFFER_3: "'updated'",
            "update private.lifecycle_offer set title=$2,description=$3,lifecycle_version=$4,capacity=$5 where id=$1::text::uuid returning *", "c.id", "lifecycle_offer", "id", "1", "";
        REVIEWED_UPDATED_LIFECYCLE_OFFER_4: "'updated'",
            "update private.lifecycle_offer set status=$2,lifecycle_version=$3,capacity=$4 where id=$1::text::uuid returning *", "c.id", "lifecycle_offer", "id", "1", "";
        REVIEWED_UPDATED_MARKET_WRITE_JOBS: "'updated'",
            "update private.market_write_jobs set lifecycle_version=$2,capacity=$4 where id=$1::text::uuid and lifecycle_version=$3 returning *", "c.id", "market_write_jobs", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_MARKET_WRITE_OFFERS: "'updated'",
            "update private.market_write_offers set lifecycle_version=$2,capacity=$4 where id=$1::text::uuid and lifecycle_version=$3 returning *", "c.id", "market_write_offers", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_MARKET_WRITE_OFFERS_2: "updated",
            "update private.market_write_offers set status=$2,lifecycle_version=$3,capacity=$5 where id=$1::text::uuid and status='draft' and lifecycle_version=$4", "id";
        REVIEWED_UPDATED_RELEASE_WRITE_JOBS: "updated",
            "update private.release_write_jobs set status=$1,lifecycle_version=$2,capacity=$4 where lifecycle_version=$3", "id";
        REVIEWED_UPDATED_RELEASE_WRITE_JOBS_2: "updated",
            "update private.release_write_jobs set claim_deadline=null,lifecycle_version=$1,capacity=$3 where lifecycle_version=$2", "id";
        REVIEWED_UPDATED_SICK_SOURCE: "'updated'",
            "update private.sick_source set capacity=$1,status=$2 returning *", "c.id", "sick_source", "id", "id", "";
        REVIEWED_UPDATED_RELEASE_WRITE_JOBS_3: "'updated'",
            "update private.release_write_jobs set status='published',lifecycle_version=$1,capacity=$2 returning *", "c.id", "release_write_jobs", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_BLOCK_EDIT_JOBS: "'updated'",
            "update private.block_edit_jobs set title=$2,description=$3,terms=$4,amount=$5::text::numeric,total_amount=$5::text::numeric,delivery_type=$6,location=coalesce($7,location),terms_version=$8,capacity=$9 where id=$1::text::uuid returning *", "c.id", "block_edit_jobs", "id", "title,description,delivery_type,location", "";
        REVIEWED_UPDATED_IMPORT_JOBS: "updated",
            "update private.import_jobs set status='filled' where id=$1::text::uuid and status='published'", "id";
    }
    ("public", "knowledge_categories", "id", "all") {
        REVIEWED_UPDATED_KNOWLEDGE_WRITE_CATEGORIES: "020b6a84ef544d54d18e3591d6fee0091d529ab308e0b58cbd8d532536340b9b";
    }
    ("public", "organisation_contacts", "id", "all") {
        REVIEWED_UPDATED_CATALOGUE_ORG_CONTACTS: "c3e6c95639757b125303995727957d4a34d2ad150f21bafbfdd844b4c0f64435";
    }
    ("public", "organisation_private_details", "organisation_id", "all") {
        REVIEWED_UPDATED_CATALOGUE_ORG_NOTES: "0bfe2bd915f3d4714473865adbabb2ee638bed403944da1ab632d31fb34d7264";
        REVIEWED_UPDATED_ORGANISATION_CREATE_DETAILS: "21a90004ff2c678d2d41fdce5d4ab9c02dd01c627cad5bf3e7227dab341c73a6";
    }
    ("public", "organisations", "id", "all") {
        REVIEWED_UPDATED_CATALOGUE_ORG_COMPANY: "'updated'",
            "update private.catalogue_org_company set name=$2,country=$3,time_zone=$4,industry=$5,city=$6,tags=$7,archived_at=$8::text::timestamptz where id=$1::text::uuid returning *", "c.id", "catalogue_org_company", "id", "1", "";
    }
    ("public", "profile_details", "user_id", "all") {
        CREATED_PROFILES_WRITE_DETAILS: "646bfa27ca68865ac1114911a4789fcd119a54a134211c75269da9131936d18e";
        UPDATED_PROFILES_WRITE_DETAILS: "aa298d23158a8cb33806adf253ed30097e80fae783a7ccd491728d79e6fbefc8";
    }
    ("public", "profiles", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_ACTIVATION_MEMBER: "601d91ea857778ff1040c971fc699c76cadbc4c205f9f82659753579282bb559";
        REVIEWED_UPDATED_ACADEMY_PERSONAL_WRITE_ACCOUNT: "77fa8eb57224826d536d1d6c093516400cc0d7ec785c934b0acf83366d5181e4";
        REVIEWED_UPDATED_ACADEMY_PERSONAL_WRITE_ACCOUNT_2: "050ede39ac6d560560f8c9ace6ceb8b72b138c97055c8f27fd8c88c763067e33";
        REVIEWED_UPDATED_ACCOUNT_WRITE_NAME: "7a98971b6df9e6871621513a2821a4307e0cb82b0f3a315035cb29ee366fb4ca";
        REVIEWED_UPDATED_ACTIVATION_PROFILE: "a2ce32321522235e22edc549642e0c67bfea76b4268929949cd9d547ebb0c125";
        REVIEWED_UPDATED_CATALOGUE_EDIT_PROFILES: "'updated'",
            "update private.catalogue_edit_profiles set display_name=$2,locale=$3,time_zone=$4 where id=$1::text::uuid returning *", "c.id", "catalogue_edit_profiles", "id", "1", "";
        REVIEWED_UPDATED_SETTINGS_PROFILE: "fe5d514afb945d361910e5d9ff9c0f69fa7e18f16edb4bea1ec311fb0d997b6f";
        REVIEWED_UPDATED_PARTICIPANT_PROFILE_WRITE: "'updated'",
            "update private.participant_profile_write set display_name=$1,locale=$2,time_zone=$3 returning *", "c.id", "participant_profile_write", "id", "1", "";
        REVIEWED_UPDATED_PROFILES_WRITE_ACCOUNT: "'updated'",
            "update private.profiles_write_account set display_name=$1,bio_de=$2,bio_en=$3,phone=$4,time_zone=$5,locale=$6 where id=auth.uid() returning *", "c.id", "profiles_write_account", "id", "1", "";
    }
    ("public", "topics", "id", "all") {
        REVIEWED_UPDATED_KNOWLEDGE_WRITE_TOPICS: "'updated'",
            "update private.knowledge_write_topics set label_de=$1,label_en=$2,kind=$3,parent_id=$4::text::uuid,aliases=$5,description_de=$6,description_en=$7,version=$8
 where id=$9::text::uuid and version=$10 and archived_at is null returning *", "c.id", "knowledge_write_topics", "id", "id", "";
        REVIEWED_UPDATED_KNOWLEDGE_WRITE_TOPICS_2: "'updated'",
            "update private.knowledge_write_topics set archived_at=$2::text::timestamptz,version=$3 where id=$1::text::uuid returning *", "c.id", "knowledge_write_topics", "id", "id", "";
    }
    ("public", "wiki_pages", "id", "all") {
        REVIEWED_UPDATED_WIKI_AUTHOR_PAGE: "005507f126e9c785680493d8bdbca1677e39c0b2ba7e198d8244c31d0af9bea1";
    }
    ("public", "wiki_revisions", "id", "all") {
        REVIEWED_CREATED_WIKI_AUTHOR_REVISION: "created",
            "insert into private.act_wiki_author_revision(page_id,version,title,locale,category_id,content,content_text,editor_id,published) values($1::text::uuid,$2,$3,$4,$5::text::uuid,$6::text::jsonb,$7,auth.uid(),$8)", "id";
    }
}
pub(crate) const REVIEWED_REPLACE_ROLES: &str = "with removed as (delete from private.grant_edit_roles where user_id=$1::text::uuid and not(role=any($2::text[])) returning user_id), added as (
 insert into private.grant_edit_roles(user_id,role) select $1::text::uuid,r from unnest($2::text[]) r on conflict do nothing returning user_id), recorded as (
 insert into private.command_business_activity(actor_id,action,resource_id,resource_kind)
 select auth.uid(),'activity.user_roles.deleted',user_id,'user_roles' from removed union all
 select auth.uid(),'activity.user_roles.created',user_id,'user_roles' from added)
 select 1 from added";
const LINKED_SESSIONS_PIN: &str =
    "be0825db6a67b58a7fdab7e3bf28907a7774e1ae7ea7b7ece9b370acd68085ee";

#[allow(dead_code)]
pub(crate) const COMPOUND: &[Hook] = &[
    (
        "public.user_roles",
        "user_id",
        "all",
        &[Signature::Statement(REVIEWED_REPLACE_ROLES)],
    ),
    (
        "public.course_sessions",
        "id",
        "all",
        &[Signature::Prior(LINKED_SESSIONS_PIN)],
    ),
    (
        "public.job_sessions",
        "id",
        "all",
        &[Signature::Prior(LINKED_SESSIONS_PIN)],
    ),
];
