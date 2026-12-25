//! Expected responses from the isolated gateway with unreachable upstreams.

pub(super) const CASES: &[(&str, u16, Option<&str>, &str)] = &[
    (
        "/functions/v1/accounts",
        503,
        Some("portal-function-accounts"),
        "GET",
    ),
    (
        "/functions/v1/accounts/v1/me",
        503,
        Some("portal-function-accounts"),
        "GET",
    ),
    (
        "/functions/v1/accounts/v1/users?limit=25",
        503,
        Some("portal-function-accounts"),
        "GET",
    ),
    (
        "/functions/v1/accounts/openapi.json",
        503,
        Some("portal-function-accounts"),
        "GET",
    ),
    (
        "/functions/v1/files",
        503,
        Some("portal-function-files"),
        "GET",
    ),
    (
        "/functions/v1/learning-lti",
        503,
        Some("portal-function-learning-lti"),
        "POST",
    ),
    (
        "/functions/v1/learning-lti",
        503,
        Some("portal-function-learning-lti"),
        "OPTIONS",
    ),
    ("/functions/v1/learning-lti", 404, None, "GET"),
    (
        "/functions/v1/learning-lti/jwks",
        503,
        Some("portal-function-learning-lti-jwks"),
        "GET",
    ),
    ("/functions/v1/learning-lti/jwks", 404, None, "POST"),
    ("/functions/v1/learning-lti/jwks/extra", 404, None, "GET"),
    (
        "/functions/v1/learning-lti/token",
        503,
        Some("portal-function-learning-lti-token"),
        "POST",
    ),
    ("/functions/v1/learning-lti/token", 404, None, "GET"),
    (
        "/functions/v1/learning-lti/deep-link-return",
        503,
        Some("portal-function-learning-lti-deep-link-return"),
        "POST",
    ),
    (
        "/functions/v1/learning-lti/deep-link-return",
        404,
        None,
        "GET",
    ),
    (
        "/functions/v1/learning-lti/registration",
        503,
        Some("portal-function-learning-lti-registration"),
        "POST",
    ),
    ("/functions/v1/learning-lti/registration", 404, None, "GET"),
    (
        "/functions/v1/learning-lti/registration/configuration",
        503,
        Some("portal-function-learning-lti-discovery"),
        "GET",
    ),
    (
        "/functions/v1/learning-lti/registration/configuration",
        404,
        None,
        "POST",
    ),
    (
        "/functions/v1/learning-lti/registration/configuration/extra",
        404,
        None,
        "GET",
    ),
    (
        "/functions/v1/learning-lti/memberships/4f252e76-30c0-4890-9b44-351c754ca240",
        503,
        Some("portal-function-learning-lti-memberships"),
        "GET",
    ),
    (
        "/functions/v1/learning-lti/memberships/4f252e76-30c0-4890-9b44-351c754ca240",
        404,
        None,
        "POST",
    ),
    (
        "/functions/v1/learning-lti/memberships/4f252e76-30c0-4890-9b44-351c754ca240/extra",
        404,
        None,
        "GET",
    ),
    (
        "/functions/v1/learning-lti/ags/4f252e76-30c0-4890-9b44-351c754ca240/lineitems",
        503,
        Some("portal-function-learning-lti-ags-lineitems"),
        "POST",
    ),
    (
        "/functions/v1/learning-lti/ags/4f252e76-30c0-4890-9b44-351c754ca240/lineitems/a7003bdc-8e36-4623-9acf-89ac92c5f83b",
        503,
        Some("portal-function-learning-lti-ags-lineitem"),
        "PUT",
    ),
    (
        "/functions/v1/learning-lti/ags/4f252e76-30c0-4890-9b44-351c754ca240/lineitems/a7003bdc-8e36-4623-9acf-89ac92c5f83b/scores",
        503,
        Some("portal-function-learning-lti-ags-scores"),
        "POST",
    ),
    (
        "/functions/v1/learning-lti/ags/4f252e76-30c0-4890-9b44-351c754ca240/lineitems/a7003bdc-8e36-4623-9acf-89ac92c5f83b/results",
        503,
        Some("portal-function-learning-lti-ags-results"),
        "GET",
    ),
    (
        "/functions/v1/learning-lti/ags/4f252e76-30c0-4890-9b44-351c754ca240/lineitems/a7003bdc-8e36-4623-9acf-89ac92c5f83b/scores",
        404,
        None,
        "GET",
    ),
    (
        "/functions/v1/learning-lti/ags/4f252e76-30c0-4890-9b44-351c754ca240/lineitems/a7003bdc-8e36-4623-9acf-89ac92c5f83b/results",
        404,
        None,
        "POST",
    ),
    (
        "/functions/v1/learning-lti/ags/4f252e76-30c0-4890-9b44-351c754ca240/lineitems/a7003bdc-8e36-4623-9acf-89ac92c5f83b/results/extra",
        404,
        None,
        "GET",
    ),
    (
        "/functions/v1/course-documents",
        503,
        Some("portal-function-course-documents"),
        "GET",
    ),
    (
        "/functions/v1/calendar-feed?token=fictional-owned-capability",
        503,
        Some("portal-function-calendar-feed"),
        "GET",
    ),
    (
        "/functions/v1/invite-lecturer",
        503,
        Some("portal-function-invite-lecturer"),
        "GET",
    ),
    (
        "/functions/v1/website-enquiries",
        503,
        Some("portal-function-website-enquiries"),
        "GET",
    ),
    ("/functions/v1/website-enquiries/extra", 404, None, "GET"),
    (
        "/functions/v1/human-login",
        503,
        Some("portal-function-human-login"),
        "GET",
    ),
    (
        "/functions/v1/human-recovery",
        503,
        Some("portal-function-human-recovery"),
        "GET",
    ),
    ("/functions/v1/human-recovery/extra", 404, None, "GET"),
    (
        "/functions/v1/company-integration",
        503,
        Some("portal-function-company-integration"),
        "GET",
    ),
    (
        "/functions/v1/company-integration/enrolments",
        503,
        Some("portal-function-company-integration"),
        "GET",
    ),
    (
        "/functions/v1/company-integration/participation",
        503,
        Some("portal-function-company-integration"),
        "GET",
    ),
    ("/functions/v1/company-integration/extra", 404, None, "GET"),
    (
        "/functions/v1/portal-api/v1/course_workspace",
        503,
        Some("portal-function-portal-api"),
        "GET",
    ),
    (
        "/functions/v1/portal-api/v1/save_course_exam_schedule",
        503,
        Some("portal-function-portal-api"),
        "PUT",
    ),
    (
        "/functions/v1/portal-api/v1/remove_course_exam_pdf",
        503,
        Some("portal-function-portal-api"),
        "DELETE",
    ),
    (
        "/functions/v1/portal-api/v1/course_workspace",
        503,
        Some("portal-function-portal-api"),
        "OPTIONS",
    ),
    (
        "/functions/v1/portal-api/v1/course_workspace",
        404,
        None,
        "POST",
    ),
    (
        "/functions/v1/portal-api/v1/mark_notifications",
        503,
        Some("portal-function-portal-api"),
        "PATCH",
    ),
    (
        "/functions/v1/portal-api/v1/course_workspace/extra",
        404,
        None,
        "GET",
    ),
    (
        "/functions/v1/portal-api/v1/Course_Workspace",
        404,
        None,
        "GET",
    ),
    (
        "/functions/v1/portal-api/events",
        503,
        Some("portal-function-portal-api"),
        "GET",
    ),
    (
        "/functions/v1/portal-api/events",
        503,
        Some("portal-function-portal-api"),
        "OPTIONS",
    ),
    ("/functions/v1/portal-api/events", 404, None, "POST"),
    ("/functions/v1/portal-api/events", 404, None, "PUT"),
    ("/functions/v1/portal-api/events/extra", 404, None, "GET"),
    ("/functions/v1/portal-api", 404, None, "GET"),
    (
        "/functions/v1/portal-api-extra/v1/course_workspace",
        404,
        None,
        "GET",
    ),
    (
        "/functions/v1/mail-admin",
        503,
        Some("portal-function-mail-admin"),
        "GET",
    ),
    ("/functions/v1/mail-admin/extra", 404, None, "GET"),
    ("/functions/v1/mail-admin-extra", 404, None, "GET"),
    ("/functions/v1/human-login/extra", 404, None, "GET"),
    ("/functions/v1/human-login-extra", 404, None, "GET"),
    ("/functions/v1/website-enquiries-extra", 404, None, "GET"),
    ("/functions/v1/accounts-extra/v1/me", 404, None, "GET"),
    ("/functions/v1/account/v1/me", 404, None, "GET"),
    ("/functions/v1/files/extra", 404, None, "GET"),
    ("/functions/v1/course-documents/extra", 404, None, "GET"),
    ("/functions/v1/calendar-feed/extra", 404, None, "GET"),
    ("/functions/v1/calendar-feed-extra", 404, None, "GET"),
    ("/functions/v1/main", 404, None, "GET"),
    ("/functions/v1/unreviewed", 404, None, "GET"),
];

pub(super) fn verify(response: &str, status: u16, route: Option<&str>) -> Result<(), &'static str> {
    let mut lines = response.lines();
    let observed = lines
        .next()
        .and_then(|line| line.strip_prefix("HTTP/1.1 "))
        .and_then(|line| line.split_ascii_whitespace().next())
        .and_then(|value| value.parse::<u16>().ok());
    if observed != Some(status) {
        return Err("Actual gateway route status differed.");
    }
    if let Some(expected) = route {
        let mut headers = lines
            .take_while(|line| !line.is_empty())
            .filter_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("x-portal-test-route")
                    .then(|| value.trim())
            });
        if !headers
            .next()
            .is_some_and(|value| value.eq_ignore_ascii_case(expected))
            || headers.next().is_some()
        {
            return Err("Actual gateway route label differed.");
        }
    }
    Ok(())
}

#[test]
fn route_probe_requires_exact_header_value_and_rejects_body_match() {
    let route = Some("portal-function-accounts");
    assert!(verify("HTTP/1.1 503 Service Unavailable\r\nX-Portal-Test-Route: portal-function-accounts\r\n\r\n", 503, route).is_ok());
    assert!(
        verify(
            "HTTP/1.1 503 Service Unavailable\r\n\r\nx-portal-test-route: portal-function-accounts",
            503,
            route
        )
        .is_err()
    );
    assert!(verify("HTTP/1.1 503 Service Unavailable\r\nx-portal-test-route: portal-function-accounts-extra\r\n\r\n", 503, route).is_err());
}
