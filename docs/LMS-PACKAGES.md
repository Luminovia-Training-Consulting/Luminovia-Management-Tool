# LMS packages and installation rights

This matrix records the package boundaries and their enforcement in the current
portal and Academy workflows. Academy means either managed or self-hosted White Label. Its signed
installation licence still controls availability. Active permits authorised
writes, grace permits the existing approved reads, and expiry denies access.
Individual package changes do not amend signed licence terms.

In the internal CMS, the Premium course workspace brings together native
modules, lessons, assignments, quizzes, exams and signed LTI launches.
Course materials surface existing published packages when the course has them.
Authorised Standard course links retain read access to published curriculum.
Academy staff use their licensed workspace for curriculum authoring, package
publication and formal assessments.

| Function | Package | Portal and Academy navigation | API and current gate | Authority and data |
| --- | --- | --- | --- | --- |
| Course templates, drafts, publication and archiving | Standard | Courses, calendar, templates, enquiries and reuse | `course_creator_drafts` and `course_creator_draft_action` in both editions. Portal uses `save_course_run` and `set_course_visibility`. Academy uses `academy_save_draft_schedule` and `academy_publish_course`. | Company or course manager scope. Preserve origin, revision and date/time zone. Offer preparation and publication are separate. |
| Series and schedule | Standard in both editions | Courses → Series and saved course detail → Edit series pattern | `course_series_classes`, `plan_course_series`, `course_series_for_run`, `revise_course_series` | Course managers and internal company authors of their own series. Academy active for editing and grace for reads. Scoped preview and confirmation preserve untouched runs and reject stale saves. |
| Reviewed course archive and restore | Standard in both editions | Courses list or Academy Learning → Manage course archive | Shared `archive_course_runs` command. Academy uses `academy_course_archive_runs` to list current and archived courses. Active licence required to write. Grace permits list reads. | Current course managers review 2–50 runs. Academy scope is active organisations in the installation. Stale states and locked courses reject the whole batch. Publication and assignments are preserved. |
| Course timeline | Standard in both editions | Course detail or workspace → Course timeline | `course_timeline` reads up to 100 milestones. Academy allows reads while active or in grace. | Current course staff see event IDs, categories and times for the exact course. Linked instructor events require assignment management authority. |
| Classes and accounts | Standard | Courses → Class, Companies → Participants, Accounts & Access | `course_class_options`, `set_course_class`, participant reservation and placement RPCs. Standard access leaves role and company checks in force. | Staff or scoped company authority. Existing account creation, invitation acceptance and linking checks still apply. |
| Enrolment and invitations | Standard | Company participants, course workspace, learner invitations | `course_enrolments`, `manage_course_enrolment`, `assign_company_participant_courses` and invitation RPCs | Own organisation and permitted course. Only verified or explicitly associated accounts. |
| Curriculum | Standard content. Internal CMS editor in the Premium workspace. | Internal Premium courses → Course content, including native module and lesson editing. Authorised Standard course links open published content. Academy offers curriculum in its licensed workspace. | `course_content_studio`, `course_content_action` and publication queue. Assessed activities use the Premium gate. | Assigned staff and enrolled learners. Keep pinned published versions, archived modules, review state and audited version changes. |
| Materials | Standard | Materials library and course workspace | `search_course_materials`, `set_course_material_metadata`, `course_material_metadata_history`, `reuse_course_material` and the file gateway | Existing ownership, format/content validation policy and exact share/version permissions. Optional malware scanning uses the shared document gateway. |
| Attendance and basic progress | Standard | Open a course from the LMS and choose Attendance, then select the session | `save_course_session_attendance`, attendance import, redacted single-session export and scoped learner workspace | Current register authority, verified attendance separate from self-report. Learners see their own status, including excused attendance. Basic enrolment completion is not a formal receipt. |
| Course statistics and instructor ratings | Standard attendance in the internal portal. Instructor ratings with active Premium. | Course workspace → Course statistics. For a company-wide rollup, open LMS → Instructor ratings. | `course_statistics` in the internal portal and `course_instructor_rating_overview` for the scoped Premium rollup | Management or exact company scope. Only completed sessions contribute to attendance statistics. Instructor ratings are aggregated after course completion. |
| Programme structure and progress | Standard | Learning → Programmes | `learning_programs`, `configure_learning_program_curriculum`, `start_learning_program_course` | Same-company course and membership only. Preserve required/elective rules, sequence, exceptions and progress. |
| Quiz, exams and question bank | Premium | Course learning activities for native quizzes and the question bank. Internal course exams group native text and timed PDF exams. Academy provides the licensed assessment views. | `course_question_bank`, `course_question_bank_action`, `course_text_exam`, `course_text_exam_action`, `course_exam_state`, `save_course_exam_schedule`, `set_course_exam_extra_time`, `submit_course_exam` and `start_course_quiz_pool` | Current role and course authority. Keep immutable versions and protect answers and marks. |
| Course group chat | Premium | LMS → Course chat, or the course workspace | `course_chat_rooms`, `course_chat_messages`, `send_course_chat_message`, `academy_ensure_course_chat` | Course managers open the room. Eligible participants and confirmed assigned lecturers can post as members. Linked company contacts can read within their organisation. |
| Graded assignments and results | Premium | LMS → Assignments and submissions, Exams, or Gradebook | `course_assignments`, `course_assignment_action`, `course_gradebook`, `course_weighted_gradebook`, `save_course_exam_grades`, `import_course_exam_grades` and `course_gradebook_export` | Course staff review submissions. Internal Premium company contacts can publish assignments and extend an individual learner’s deadline. Learners see their own released results. |
| Competencies, portfolio and formal receipts | Premium | Course results, portfolio, receipt download | `course_competencies`, `course_competency_action`, `learning_portfolio`, `learning_portfolio_command`, `course_completion_status` and `completion_issue` through the edition’s workspace action RPC | Retain scoped evidence and revocation history. No new formal receipt on Standard. |
| SCORM | Standard static content. Premium interactive runtime and formal evidence. | Academy package review and publication. Existing published packages appear in CMS course materials. | `course_scorm_packages`, `course_scorm_download` and `course_scorm_action` use the Standard course context for static versions. `read_course_scorm_runtime` and `save_course_scorm_runtime` retain Premium. | Academy staff publish an exact package version. Learners receive course-scoped packages and their own runtime state. Static content keeps exact-version validation and inert playback. Progress first recorded in Standard stays out of xAPI even after an upgrade. |
| H5P | Standard ungraded practice. Premium question import, assessed playback and evidence. | Academy packages and question import. Existing published activities appear in CMS course materials. | `course_h5p_packages`, `course_h5p_download` and `course_h5p_action` use the shared course-content context for publications explicitly marked as practice. `course_h5p_question_import`, `course_h5p_collection_import` and interaction export keep their existing gates. | Academy staff review imports. Learners receive course-scoped packages. Practice progress stores completion without scores and is excluded from xAPI exports. Existing assessed publications retain their mode. |
| LTI | Standard basic manual resource registration and launch. Premium grade services and existing Advantage workflows. | Course LTI tools | `course_lti_tools`, `save_course_lti_tool` and `prepare_lti_launch` use the shared course scope. Standard exposes basic manual tools without Advantage settings, selected placements or grading records. Deep Linking review and dynamic registration preserve their existing gates. AGS uses `configure_course_lti_ags`, `course_lti_ags_grades` and `lti_ags_service`. | Tool deployment, selected resource, launch receipt and role scope bind access. Grade exchange is separate from launch. `lti_resource_memberships` keeps its own roster disclosure checks. |
| xAPI | Standard native progress. Premium integration evidence and delivery. | Learning and integrations | `course_xapi_statements`, `course_xapi_delivery_monitor` and `report_course_xapi_delivery` protect exports and delivery. Existing records include released grades, package completions and interactions. | Standard enrolment state supplies native progress without writing statements. Exports and reporting preserve staff scope, destination and event identity. |

## Routes by installation

| Area | Luminovia portal | White Label Academy |
| --- | --- | --- |
| LMS tools and reports | `/lms` lists available courses first. The selected course contains its tools, assessments and statistics. `/lms?view=analytics` opens authorised portfolio reports. `/lms?view=instructorRatings` opens the company rating overview. | `/learning` and authorised course workspaces expose the tools allowed by the installed licence. |
| Course planning | `/courses` with the calendar at `/calendar`, templates in `/courses?tab=templates` and reviewed enquiries at `/enquiries`. Saved copies and series can open `/courses?editRun=<id>`. | `/learning` contains authorised draft creation and the shared series form. `/courses` redirects to the Academy course hub. |
| Company and learner access | Company participants at `/clients` or `/admin/clients`. Accounts at `/admin/accounts`. Course assignments, withdrawal and attendance use the authorised workspace at `/courses/<id>/workspace`. | Academy account roles and participant management apply to the current installation. Authorised staff manage the course roster and attendance at `/courses/<id>/workspace`. |
| Content, materials and programmes | `/courses/<id>/workspace#course-materials` for files and existing packages. Use `/courses/<id>/workspace#course-curriculum` for native Premium modules and lessons, including authoring for scoped staff and publication for learners. The materials library and programmes use `/learning?view=materials` and `/learning?view=programmes`. | The workspace and learning routes expose the authoring and playback supported by the signed installation licence. |
| Assessment and evidence | Native assignments and quizzes are available in the workspace. Open `/courses/<id>/workspace#course-exam` to author, sit or grade a text or timed PDF exam according to course permissions. Results and personal evidence keep their role and ownership checks. | The learning routes expose the licensed Academy views, including creation of formal exams where entitled. Grace and expiry follow the installation licence. |

The approved White Label setup selects the Academy's LMS package separately from the managed or self-hosted installation. The Academy's signed edition and release still control installation access. The Learning course directory and `my_course_workspaces` list authorised courses in either package. A course can be visible in Standard with `lms_enabled` set to `false`; that flag represents Premium access. The scoped workspace still returns the schedule, permitted materials and the learner’s own enrolment and attendance where available. An approved `lms-standard` licence enables the shared Standard workflows. An existing `lms` licence continues to include the full previously licensed scope, including Premium. Version 2 licence requests can select `lms_package` as `standard` or `premium`. Renewal of a Standard licence requires an explicit package. Package changes apply only after installing the newly signed terms. Grace keeps approved reads available and expiry closes the course profile. A downgrade retains published versions, assessment records and issued receipts in their existing scope.

Standard includes internal participant invitation, class placement, enrolment,
the attendance register, ordinary course materials, published curriculum and
programme operations. The material picker lists eligible format-validated versions for course managers.
Ordinary material metadata and reuse are available in Standard with the existing file ownership and scope checks. Changing competency links still requires Premium. Standard programme progress can use a completed enrolment
where there is no formal receipt history. If a receipt exists, its revocation
still withdraws the corresponding credit.

The series creation form accepts a per-run teaching-day count and daily
start/end override in the shared time zone. Saved patterns can be edited for selected eligible future drafts after a new preview. Legacy schedules keep their exact dates until a rule is entered and confirmed. Course detail combines visible sessions with
the recorded creation and archive dates. Current staff also see committed series changes, publication and class events in the same timeline in the internal portal and Academy via `course_timeline`. Recorded archive and restore transitions remain visible after restoration. Managers with assignment authority see confirmation and release on the exact linked course. The timeline provides only the event category and time. The same archive and restore transaction serves the internal course list and the Academy archive. A reviewed copy opens the saved draft in the portal course editor. Saved series link to the relevant run and its shared pattern editor.

## Company activation in the internal CMS

In **Administration → Companies**, select the organisation and open the
**LMS for …** area near the company name. It shows **Standard active**,
**Premium active** or **Premium paused**, and links to the company's eligible
classes and participants. An administrator grants the Premium entitlement there.
Administration and management can pause or resume a granted entitlement and
allow active, linked business accounts to operate it from their own company
panel. Turning delegation off preserves the current activation and returns
control to staff. Removing the entitlement disables Premium. Pausing keeps
existing content and Standard classes, participant management, course
enrolment, materials and attendance available. The Academy uses its signed
licence.

In the company's LMS classes view, create a class with a name and optional
meeting URL, then use its roster to place existing participants. The participant
list has direct actions for inviting a person by email and enrolling an existing
participant into published upcoming courses.

The organisation-scoped RPC `company_lms_activation` returns the entitlement,
activation, delegation, revision and staff capability. Writes through
`set_company_lms_activation` require the observed revision and record the actor,
organisation and change in the audit log.
