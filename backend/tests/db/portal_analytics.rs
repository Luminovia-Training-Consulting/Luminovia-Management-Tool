//! Ported from `scripts/portal-analytics-db-tests.mjs`.
//! Verify reports through authenticated callers on the fully migrated database.

use serde_json::Value;

use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn num_list(arr: &[Value], extract: impl Fn(&Value) -> Option<f64>) -> Vec<Option<f64>> {
    arr.iter().map(extract).collect()
}

fn int_list(arr: &[Value], key: &str) -> Vec<i64> {
    arr.iter()
        .map(|item| {
            item[key]
                .as_i64()
                .or_else(|| {
                    item[key]
                        .as_f64()
                        .filter(|v| v.is_finite() && v.fract() == 0.0)
                        .map(|v| v as i64)
                })
                .expect("expected integer field")
        })
        .collect()
}

#[tokio::test]
async fn db_portal_analytics() {
    if !crate::qa::require_portal_test_mode("db_portal_analytics") {
        return;
    }

    with_default_test_database("portal_analytics", |db| async move {
        let instructor = random_uuid();
        let other = random_uuid();
        let client = random_uuid();
        let outsider = random_uuid();
        let manager = random_uuid();
        let administrator = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let other_run = random_uuid();
        let document = random_uuid();
        let version = random_uuid();
        let invoice = random_uuid();
        let customer_invoice = random_uuid();
        let receipt = random_uuid();
        let refund = random_uuid();
        let contract = random_uuid();
        let correction = random_uuid();
        let lecturer_payment = random_uuid();

        let roles = [
            (&instructor, "lecturer"),
            (&other, "lecturer"),
            (&client, "client"),
            (&outsider, "participant"),
            (&manager, "management"),
            (&administrator, "admin"),
        ];
        let users_values = roles
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email)\n    values {users_values};\n    insert into public.user_roles(user_id,role)\n    values {roles_values};\n    update public.profiles set time_zone='Europe/Berlin';\n    insert into public.organisations(id,name,time_zone)\n      values({org_q},'Fictional Berlin School','Europe/Berlin'),\n            ({other_org_q},'Fictional Brisbane School','Australia/Brisbane');\n    insert into public.client_organisation_memberships(user_id,organisation_id) values({client_q},{org_q});\n    insert into public.course_templates(id,title) values({template_q},'Fictional course');\n    insert into public.course_runs(id,template_id,organisation_id)\n      values({run_q},{template_q},{org_q}),({other_run_q},{template_q},{other_org_q});",
            org_q = q(&org),
            other_org_q = q(&other_org),
            client_q = q(&client),
            template_q = q(&template),
            run_q = q(&run),
            other_run_q = q(&other_run),
        ))
        .await?;

        #[allow(clippy::too_many_arguments)]
        let make_assignment = |course: &str,
                               lecturer: &str,
                               currency: &str,
                               net: f64,
                               offered: f64,
                               gross: Option<f64>,
                               starts: &str,
                               ends: &str,
                               state: &str,
                               released: bool| {
            let db = db.clone();
            let run_id = run.clone();
            let org_id = org.clone();
            let other_org_id = other_org.clone();
            let course = course.to_owned();
            let lecturer = lecturer.to_owned();
            let currency = currency.to_owned();
            let starts = starts.to_owned();
            let ends = ends.to_owned();
            let state = state.to_owned();
            async move {
                let job = random_uuid();
                let claim = random_uuid();
                let released_sql = if released { "now()" } else { "null" };
                db.sql(&format!(
                    "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)\n      values({},{},'Fictional assignment','Fictional school','online','filled',{offered},{},'fixed_total',{offered},'Fictional terms');\n      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version)\n      values({},{},{},{},{},{net},{},'fixed_total',{net},'Fictional terms',1);\n      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at,released_at)\n      values({},{},{},{},{released_sql});",
                    q(&job),
                    q(&course),
                    q(&currency),
                    q(&claim),
                    q(&job),
                    q(&lecturer),
                    q(&random_uuid()),
                    q(&state),
                    q(&currency),
                    q(&claim),
                    q(&lecturer),
                    q(&starts),
                    q(&ends),
                ))
                .await?;
                if let Some(gross_val) = gross {
                    let organisation = if course == run_id {
                        &org_id
                    } else {
                        &other_org_id
                    };
                    let platform_total = gross_val - net;
                    db.sql(&format!(
                        "insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)\n        values({},{},{},{},{gross_val},{gross_val},50,{platform_total},{net},{net},{});",
                        q(&claim),
                        q(&job),
                        q(organisation),
                        q(&lecturer),
                        q(&currency),
                    ))
                    .await?;
                }
                Ok::<String, QaError>(claim)
            }
        };

        let claim = make_assignment(
            &run,
            &instructor,
            "EUR",
            100.0,
            100.0,
            Some(200.0),
            "2026-03-31T21:30:00Z",
            "2026-03-31T22:30:00Z",
            "confirmed",
            false,
        )
        .await?;
        db.sql(&format!(
            "insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n    values({},{},'2026-04-10T08:00:00Z','2026-04-10T09:00:00Z');",
            q(&claim),
            q(&instructor),
        ))
        .await?;
        make_assignment(
            &other_run,
            &other,
            "EUR",
            499.50,
            499.50,
            Some(999.0),
            "2026-04-11T08:00:00Z",
            "2026-04-11T10:00:00Z",
            "confirmed",
            false,
        )
        .await?;
        make_assignment(
            &run,
            &instructor,
            "EUR",
            0.0,
            0.0,
            None,
            "2026-04-12T08:00:00Z",
            "2026-04-12T09:00:00Z",
            "confirmed",
            false,
        )
        .await?;
        make_assignment(
            &run,
            &instructor,
            "EUR",
            100.0,
            100.0,
            Some(300.0),
            "2026-04-13T08:00:00Z",
            "2026-04-13T09:00:00Z",
            "cancelled",
            true,
        )
        .await?;
        make_assignment(
            &run,
            &instructor,
            "AUD",
            150.0,
            833.0,
            Some(250.0),
            "2060-04-10T08:00:00Z",
            "2060-04-10T10:00:00Z",
            "confirmed",
            false,
        )
        .await?;
        make_assignment(
            &run,
            &instructor,
            "CHF",
            90.0,
            90.0,
            Some(180.0),
            "2060-04-15T08:00:00Z",
            "2060-04-15T09:00:00Z",
            "confirmed",
            false,
        )
        .await?;
        make_assignment(
            &run,
            &instructor,
            "USD",
            70.0,
            70.0,
            Some(160.0),
            "2060-04-16T08:00:00Z",
            "2060-04-16T09:00:00Z",
            "confirmed",
            false,
        )
        .await?;

        let sha_b = "b".repeat(64);
        db.sql(&format!(
            "with offer as (\n    insert into public.jobs(course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,capacity,capacity_basis)\n    select {run_q}::uuid,'Fictional open offer ' || n,'Fictional school','online','published',100,'AUD','fixed_total',100,'Fictional terms',1,'per_position'\n    from generate_series(1,3) as offer_number(n)\n    returning id\n  )\n  insert into public.job_sessions(job_id,starts_at,ends_at)\n  select id,'2060-04-12T08:00:00Z','2060-04-12T10:00:00Z' from offer;\n\n  insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n    values({document_q},{instructor_q},{instructor_q},'personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean',{doc_client_q});\n  insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)\n    values({version_q},{document_q},{instructor_q},{ver_client_q},1,{obj_path_q},'Fictional invoice.pdf','application/pdf',100,{sha_b_q},'clean');\n  insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id)\n    values({invoice_q},{instructor_q},'Fictional-1','2026-04-12','2026-04-30','EUR',100,{version_q},{inv_client_q});\n  insert into public.payment_records(id,invoice_id,amount,currency,paid_at,recorded_by,client_id,voided_at,voided_by)\n    values({lecturer_payment_q},{invoice_q},75,'EUR','2026-04-16T10:00Z',{admin_q},{pay1_client_q},null,null),\n      ({pay2_id_q},{invoice_q},25,'EUR','2026-04-17T10:00Z',{admin_q},{pay2_client_q},now(),{admin_q});\n  insert into private.accounting_customer_invoices(id,organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256)\n    values({cust_inv_q},{org_q},{admin_q},'Fictional customer 1','2026-04-12','2026-04-30','EUR',200,200,'','[]',{document_q},{version_q},{sha_b_q});\n  insert into private.accounting_customer_payments(id,invoice_id,amount,paid_at,reference,recorded_by)\n    values({receipt_q},{cust_inv_q},60,'2026-04-18T10:00Z','Fictional receipt',{admin_q});\n  insert into private.accounting_customer_payments(invoice_id,amount,paid_at,reference,recorded_by,reverses_id)\n    values({cust_inv_q},60,'2026-05-05T10:00Z','Fictional reversal',{admin_q},{receipt_q});\n  insert into private.accounting_customer_refunds(id,invoice_id,amount,refunded_at,reference,recorded_by)\n    values({refund_q},{cust_inv_q},20,'2026-04-26T10:00Z','Fictional refund',{admin_q});\n  insert into private.accounting_customer_refunds(invoice_id,amount,reference,recorded_by,reverses_id,created_at)\n    values({cust_inv_q},20,'Fictional refund reversal',{admin_q},{refund_q},'2026-05-06T10:00Z');\n  insert into public.contracts(id,user_id,status,effective_from,version)\n    values({contract_q},{instructor_q},'active','2026-01-01T00:00Z',1);\n  insert into private.invoice_series_corrections(id,claim_id,contract_id,contract_version,currency,reviewed_total,credited,credited_payment_ids,basis,due_on,note,proposed_by,client_id,responded_at,accepted)\n    values({correction_q},{claim_q},{contract_q},1,'EUR',65,75,array[{lecturer_payment_q}::uuid],'{{}}','2026-05-31','Fictional accepted correction',{admin_q},{corr_client_q},'2026-05-01T10:00Z',true);\n  insert into private.invoice_series_repayments(correction_id,amount,received_on,reference,recorded_by,client_id)\n    values({correction_q},10,'2026-05-10','Fictional repayment',{admin_q},{repay_client_q});",
            run_q = q(&run),
            document_q = q(&document),
            instructor_q = q(&instructor),
            doc_client_q = q(&random_uuid()),
            version_q = q(&version),
            ver_client_q = q(&random_uuid()),
            obj_path_q = q(&format!("{instructor}/{version}")),
            sha_b_q = q(&sha_b),
            invoice_q = q(&invoice),
            inv_client_q = q(&random_uuid()),
            lecturer_payment_q = q(&lecturer_payment),
            admin_q = q(&administrator),
            pay1_client_q = q(&random_uuid()),
            pay2_id_q = q(&random_uuid()),
            pay2_client_q = q(&random_uuid()),
            cust_inv_q = q(&customer_invoice),
            org_q = q(&org),
            receipt_q = q(&receipt),
            refund_q = q(&refund),
            contract_q = q(&contract),
            correction_q = q(&correction),
            claim_q = q(&claim),
            corr_client_q = q(&random_uuid()),
            repay_client_q = q(&random_uuid()),
        ))
        .await?;

        let call = |who: &str, expression: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let sql_stmt = format!("select public.{expression}");
            async move {
                let raw = db.actor_with_aal(&who, "aal1", &sql_stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let access = |who: &str| call(who, "analytics_access()");
        let report = |who: &str,
                      scope: &str,
                      organisation: Option<&str>,
                      from: &str,
                      until: &str| {
            let org_sql = organisation.map_or_else(|| "null".to_owned(), q);
            call(
                who,
                &format!(
                    "analytics_report({},{},{},{org_sql})",
                    q(scope),
                    q(from),
                    q(until)
                ),
            )
        };
        let report_default = |who: &str, scope: &str, organisation: Option<&str>| {
            report(who, scope, organisation, "2026-03-01", "2026-06-01")
        };

        let client_access = access(&client).await?;
        let client_orgs: Vec<&str> = client_access["organisations"]
            .as_array()
            .ok_or_else(|| QaError::new("expected array"))?
            .iter()
            .filter_map(|o| o["id"].as_str())
            .collect();
        assert_eq!(client_orgs, vec![org.as_str()]);
        assert_eq!(access(&instructor).await?["personal"], true);
        assert_eq!(access(&administrator).await?["personal"], false);
        assert_eq!(access(&manager).await?["staff"], true);
        assert_eq!(
            access(&outsider).await?["organisations"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );

        for (fut, code) in [
            (
                report_default(&client, "company", Some(&other_org)).await,
                "42501",
            ),
            (report_default(&client, "company", None).await, "42501"),
            (report_default(&client, "staff", None).await, "42501"),
            (report_default(&instructor, "staff", None).await, "42501"),
            (
                report_default(&administrator, "personal", None).await,
                "42501",
            ),
            (report_default(&outsider, "personal", None).await, "42501"),
            (
                report_default(&instructor, "personal", Some(&org)).await,
                "22023",
            ),
            (
                report(&administrator, "staff", None, "2026-01-01", "2029-01-01").await,
                "22023",
            ),
        ] {
            let err = fut.expect_err("expected analytics_report rejection");
            assert!(err.matches(code), "expected {code}, got {err}");
        }
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.analytics_report(text,date,date,uuid)','EXECUTE')")
                .await?,
            "f"
        );

        let own = report_default(&instructor, "personal", None).await?;
        let own_months = own["months"]
            .as_array()
            .ok_or_else(|| QaError::new("expected own.months array"))?;
        assert_eq!(int_list(own_months, "past_minutes"), vec![30, 150, 0]);
        assert_eq!(int_list(own_months, "past_assignments"), vec![1, 1, 0]);
        assert_eq!(
            num_list(own_months, |m| m["currencies"]["EUR"]["past_net"].as_f64()),
            vec![Some(100.0), Some(0.0), Some(0.0)]
        );
        assert_eq!(
            num_list(own_months, |m| {
                m["currencies"]["EUR"]["lecturer_cash"].as_f64()
            }),
            vec![Some(0.0), Some(75.0), Some(-10.0)]
        );
        assert!(own_months[0]["currencies"]["EUR"]["past_gross"].is_null());

        let clipped = report(&instructor, "personal", None, "2026-04-01", "2026-04-02").await?;
        assert_eq!(clipped["months"][0]["past_minutes"].as_f64(), Some(30.0));
        assert_eq!(clipped["months"][0]["past_assignments"].as_i64(), Some(0));

        let company = report_default(&client, "company", Some(&org)).await?;
        let company_months = company["months"]
            .as_array()
            .ok_or_else(|| QaError::new("expected company.months array"))?;
        assert_eq!(
            num_list(company_months, |m| {
                m["currencies"]["EUR"]["past_gross"].as_f64()
            }),
            vec![Some(200.0), Some(0.0), Some(0.0)]
        );
        assert_eq!(
            num_list(company_months, |m| {
                m["currencies"]["EUR"]["customer_cash"].as_f64()
            }),
            vec![Some(0.0), Some(40.0), Some(-40.0)]
        );
        assert_eq!(
            company_months[1]["currencies"]["EUR"]["missing_gross"].as_i64(),
            Some(1)
        );
        assert!(company_months[0]["currencies"]["EUR"]["past_net"].is_null());
        assert!(company_months[1]["currencies"]["EUR"]["lecturer_cash"].is_null());

        let all = report_default(&administrator, "staff", None).await?;
        assert_eq!(
            all["months"][1]["currencies"]["EUR"]["past_gross"].as_f64(),
            Some(999.0)
        );
        assert_eq!(all["months"][1]["past_minutes"].as_f64(), Some(270.0));
        let filtered = report_default(&administrator, "staff", Some(&other_org)).await?;
        assert_eq!(
            filtered["months"][1]["currencies"]["EUR"]["past_net"].as_f64(),
            Some(499.50)
        );
        assert!(filtered["months"][1]["currencies"]["EUR"]["lecturer_cash"].is_null());
        assert!(
            filtered["months"]
                .as_array()
                .ok_or_else(|| QaError::new("expected filtered.months array"))?
                .iter()
                .all(|m| m["currencies"]["EUR"]["customer_cash"].as_f64() == Some(0.0))
        );

        let future = report(
            &administrator,
            "staff",
            Some(&org),
            "2060-04-01",
            "2060-05-01",
        )
        .await?;
        assert_eq!(future["months"][0]["open_positions"].as_i64(), Some(3));
        assert_eq!(future["months"][0]["future_minutes"].as_f64(), Some(240.0));
        assert_eq!(future["months"][0]["future_assignments"].as_i64(), Some(3));
        assert_eq!(
            future["months"][0]["currencies"]["AUD"]["future_net"].as_f64(),
            Some(150.0)
        );
        assert_eq!(
            future["months"][0]["currencies"]["AUD"]["future_gross"].as_f64(),
            Some(250.0)
        );
        assert_eq!(
            future["months"][0]["currencies"]["EUR"]["future_gross"].as_f64(),
            Some(0.0)
        );
        assert_eq!(
            future["months"][0]["currencies"]["CHF"]["future_net"].as_f64(),
            Some(90.0)
        );
        assert_eq!(
            future["months"][0]["currencies"]["CHF"]["future_gross"].as_f64(),
            Some(180.0)
        );
        assert_eq!(
            future["months"][0]["currencies"]["USD"]["future_net"].as_f64(),
            Some(70.0)
        );
        assert_eq!(
            future["months"][0]["currencies"]["USD"]["future_gross"].as_f64(),
            Some(160.0)
        );
        assert_eq!(
            future["months"][0]["currencies"]["USD"]["known_platform_margin"].as_f64(),
            Some(90.0)
        );
        assert!(company_months[0]["currencies"]["EUR"]["known_platform_margin"].is_null());
        assert!(own_months[0]["currencies"]["EUR"]["known_platform_margin"].is_null());

        // One course can have several accepted positions, even in different currencies.
        let forecast = |from: &str, until: &str| {
            call(
                &administrator,
                &format!("finance_forecast({},{},'confirmed'::text)", q(from), q(until)),
            )
        };
        let year = forecast("2060-01-01", "2061-01-01").await?;
        assert_eq!(
            (
                year["confirmed_course_count"].as_i64(),
                year["confirmed_assignment_count"].as_i64()
            ),
            (Some(1), Some(3))
        );
        let april: Vec<_> = year["months"]
            .as_array()
            .ok_or_else(|| QaError::new("expected year.months array"))?
            .iter()
            .filter(|m| m["month"] == "2060-04-01")
            .map(|m| {
                (
                    m["currency"].as_str().unwrap_or_default().to_owned(),
                    m["accepted_lecturer_cost"].as_f64(),
                    m["accepted_gross_known"].as_f64(),
                    m["accepted_margin_known"].as_f64(),
                )
            })
            .collect();
        assert_eq!(
            april,
            vec![
                ("AUD".to_owned(), Some(150.0), Some(250.0), Some(100.0)),
                ("CHF".to_owned(), Some(90.0), Some(180.0), Some(90.0)),
                ("USD".to_owned(), Some(70.0), Some(160.0), Some(90.0)),
            ]
        );
        let mid_month = forecast("2060-04-14", "2060-04-16").await?;
        assert_eq!(
            (
                mid_month["confirmed_course_count"].as_i64(),
                mid_month["confirmed_assignment_count"].as_i64()
            ),
            (Some(1), Some(1))
        );
        let mid_currencies: Vec<_> = mid_month["months"]
            .as_array()
            .ok_or_else(|| QaError::new("expected mid_month.months array"))?
            .iter()
            .filter_map(|m| m["currency"].as_str())
            .collect();
        assert_eq!(mid_currencies, vec!["CHF"]);
        let historical = forecast("2026-03-01", "2026-05-01").await?;
        assert_eq!(
            (
                historical["confirmed_course_count"].as_i64(),
                historical["confirmed_assignment_count"].as_i64()
            ),
            (Some(2), Some(3))
        );

        // Legacy internal staffing has one customer price, even when two lecturers
        // were confirmed. The later placement's lower ID must not take that price.
        let internal_job = random_uuid();
        let first_claim = "00000000-0000-4000-8000-000000000002";
        let second_claim = "00000000-0000-4000-8000-000000000001";
        db.sql(&format!(
            "begin;\n    alter table public.jobs disable trigger keep_single_lecturer_capacity;\n    set constraints all immediate;\n    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,\n      amount,total_amount,currency,rate_unit,terms,company_internal,capacity,capacity_basis)\n      values({internal_job_q},{run_q},'Fictional internal course','Fictional school','online','filled',\n        0,0,'EUR','fixed_total','Fictional retained placement',true,2,'per_position');\n    alter table public.jobs enable trigger keep_single_lecturer_capacity;\n    insert into private.company_lecturers(organisation_id,lecturer_id) values ({org_q},{instructor_q}),({org_q},{other_q});\n    alter table public.job_claims disable trigger claim_capacity_guard;\n    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)\n      values ({first_claim_q},{internal_job_q},{instructor_q},{k1_q},0,0,'EUR','fixed_total','Fictional retained placement',1),\n        ({second_claim_q},{internal_job_q},{other_q},{k2_q},0,0,'EUR','fixed_total','Fictional retained placement',1);\n    alter table public.job_claims enable trigger claim_capacity_guard;\n    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n      values ({first_claim_q},{instructor_q},'2070-09-11T08:00:00Z','2070-09-11T10:00:00Z'),\n        ({second_claim_q},{other_q},'2070-09-12T08:00:00Z','2070-09-12T10:00:00Z');\n    insert into private.internal_course_revenue(job_id,amount) values ({internal_job_q},5250);\n    commit;",
            internal_job_q = q(&internal_job),
            run_q = q(&run),
            org_q = q(&org),
            instructor_q = q(&instructor),
            other_q = q(&other),
            first_claim_q = q(first_claim),
            second_claim_q = q(second_claim),
            k1_q = q(&random_uuid()),
            k2_q = q(&random_uuid()),
        ))
        .await?;

        let first_day = forecast("2070-09-11", "2070-09-12").await?;
        let second_day = forecast("2070-09-12", "2070-09-13").await?;
        let both_days = forecast("2070-09-11", "2070-09-13").await?;
        assert_eq!(
            (
                first_day["months"][0]["accepted_gross_known"].as_f64(),
                second_day["months"][0]["accepted_gross_known"].as_f64()
            ),
            (Some(5250.0), Some(0.0))
        );
        assert_eq!(
            (
                both_days["confirmed_course_count"].as_i64(),
                both_days["confirmed_assignment_count"].as_i64(),
                both_days["months"][0]["unpriced_internal_count"].as_i64(),
                both_days["months"][0]["accepted_margin_known"].as_f64(),
            ),
            (Some(1), Some(2), Some(0), Some(5250.0))
        );

        let authorised_money = &report(&administrator, "staff", Some(&org), "2070-09-11", "2070-09-13")
            .await?["months"][0]["currencies"]["EUR"];
        let company_money =
            &report(&client, "company", Some(&org), "2070-09-11", "2070-09-13").await?["months"][0]
                ["currencies"]["EUR"];
        assert_eq!(
            (
                authorised_money["future_gross"].as_f64(),
                authorised_money["known_platform_margin"].as_f64(),
                authorised_money["missing_gross"].as_i64(),
            ),
            (Some(5250.0), Some(5250.0), Some(0))
        );
        assert_eq!(company_money["future_gross"].as_f64(), Some(0.0));
        assert!(company_money["known_platform_margin"].is_null());

        let lecturer_month_money = |lecturer: &str| {
            let expr = format!(
                "staff_lecturer_finance_report({},'2070-09-11','2070-09-12')",
                q(lecturer)
            );
            let call_fut = call(&administrator, &expr);
            async move {
                let individual = call_fut.await?;
                Ok::<Value, QaError>(individual["months"][0]["currencies"][0].clone())
            }
        };
        let first_lecturer = lecturer_month_money(&instructor).await?;
        let second_lecturer = lecturer_month_money(&other).await?;
        assert_eq!(first_lecturer["gross"].as_str(), Some("5250.00"));
        assert_eq!(first_lecturer["platform"].as_str(), Some("5250.00"));
        assert_eq!(first_lecturer["missing_gross"].as_i64(), Some(0));
        assert!(second_lecturer["gross"].is_null());
        assert!(second_lecturer["platform"].is_null());
        assert_eq!(second_lecturer["missing_gross"].as_i64(), Some(0));

        db.sql(&format!(
            "delete from private.internal_course_revenue where job_id = {}",
            q(&internal_job)
        ))
        .await?;
        assert_eq!(
            lecturer_month_money(&instructor).await?["missing_gross"].as_i64(),
            Some(1)
        );
        assert_eq!(
            lecturer_month_money(&other).await?["missing_gross"].as_i64(),
            Some(0)
        );

        db.sql("delete from public.role_permissions where role='management' and permission in ('finance.manage','finance.gross.read')").await?;
        let operational = report_default(&manager, "staff", None).await?;
        assert_eq!(operational["can_model_pipeline"], false);
        assert!(operational["months"][0]["currencies"]["EUR"]["past_net"].is_null());
        assert!(operational["months"][0]["currencies"]["EUR"]["past_gross"].is_null());
        assert!(operational["months"][0]["currencies"]["EUR"]["known_platform_margin"].is_null());

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(&client)
        ))
        .await?;
        let err = report_default(&client, "company", Some(&org))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            access(&client).await?["organisations"].as_array().map(Vec::len),
            Some(0)
        );

        println!("PASS Role-scoped analytics, currency isolation, date clipping and recorded payments.");
        Ok(())
    })
    .await
    .expect("db_portal_analytics failed");
}

#[tokio::test]
async fn db_portal_analytics_academy() {
    if !crate::qa::require_portal_test_mode("db_portal_analytics_academy") {
        return;
    }

    with_default_test_database("portal_analytics_academy", |db| async move {
        let admin = random_uuid();
        db.sql(&format!(
            "select private.provision_customer_installation({},'customer-self-hosted');\n    insert into auth.users(id,email) values({},'fictional-admin@example.invalid');\n    insert into public.user_roles(user_id,role) values({},'admin');",
            q(&random_uuid()),
            q(&admin),
            q(&admin),
        ))
        .await?;
        let access = db
            .actor_json(&admin, "select public.analytics_access()")
            .await?;
        assert_eq!(
            access,
            serde_json::json!({
                "personal": false,
                "staff": false,
                "time_zone": null,
                "organisations": []
            })
        );
        let err = db
            .actor(
                &admin,
                "select public.analytics_report('staff','2026-04-01','2026-05-01')",
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!("PASS Internal brokerage analytics are denied in the dedicated Academy edition.");
        Ok(())
    })
    .await
    .expect("db_portal_analytics_academy failed");
}
