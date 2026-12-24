//! Programmatic OpenAPI 3.1.0 specification for `/functions/v1/accounts` powered by `utoipa`.

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::OnceLock;
use utoipa::ToSchema;
use utoipa::openapi::path::{
    HttpMethod, Operation, OperationBuilder, ParameterBuilder, ParameterIn, PathItemBuilder,
    PathsBuilder,
};
use utoipa::openapi::request_body::RequestBodyBuilder;
use utoipa::openapi::schema::{
    AdditionalProperties, AllOfBuilder, AnyOfBuilder, ArrayBuilder, ComponentsBuilder, KnownFormat,
    ObjectBuilder, SchemaFormat, SchemaType, Type,
};
use utoipa::openapi::security::{
    ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityRequirement, SecurityScheme,
};
use utoipa::openapi::{
    Content, InfoBuilder, OpenApi, OpenApiVersion, Ref, Required, Response, ResponseBuilder,
    ResponsesBuilder, Server,
};

const PROBLEM_JSON: &str = "application/problem+json";
const KIND_PATTERN: &str = "^[a-z_]{1,40}$";
const ME_USER_ID_PATTERN: &str = "^LV-(?:[0-9A-F]{4}-){4}[0-9A-F]{4}$";
const DIRECTORY_USER_ID_PATTERN: &str = "^LV-[0-9A-F]{4}(?:-[0-9A-F]{4}){4}$";
const PASSWORD_PATTERN: &str =
    r"^(?=.*[A-Z])(?=.*[a-z])(?=.*[0-9])(?=.*[!@#$%^&*()_+\-=\[\]{}|;:,.<>?/]).+$";
const NON_WHITESPACE_PATTERN: &str = r"\S";

/// Supported Luminovia account role identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccountRole {
    Admin,
    Management,
    SeniorLecturer,
    Lecturer,
    Client,
    Participant,
    Guest,
}

/// Supported portal interface locales for account profiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AccountLocale {
    De,
    En,
}

/// RFC 9457 Problem Details body with backward-compatible Luminovia extension members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ProblemDetails {
    /// URI reference identifying the problem type (`urn:luminovia:problem:<slug>`).
    #[serde(rename = "type")]
    pub problem_type: String,
    /// Short, human-readable summary of the HTTP problem type.
    pub title: String,
    /// HTTP status code generated for this occurrence.
    pub status: u16,
    /// Safe, occurrence-specific explanation (masked on 5xx if not a fixed slug).
    pub detail: String,
    /// URI reference identifying this specific request occurrence when a request ID is present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
}

fn string_schema() -> ObjectBuilder {
    ObjectBuilder::new().schema_type(Type::String)
}

fn nullable_string() -> ObjectBuilder {
    ObjectBuilder::new().schema_type(SchemaType::Array(vec![Type::String, Type::Null]))
}

fn uuid_string() -> ObjectBuilder {
    string_schema().format(Some(SchemaFormat::Custom("uuid".to_owned())))
}

fn nullable_uuid_string() -> ObjectBuilder {
    nullable_string().format(Some(SchemaFormat::Custom("uuid".to_owned())))
}

fn email_string() -> ObjectBuilder {
    string_schema().format(Some(SchemaFormat::KnownFormat(KnownFormat::Email)))
}

fn nullable_email_string() -> ObjectBuilder {
    nullable_string().format(Some(SchemaFormat::KnownFormat(KnownFormat::Email)))
}

fn datetime_string() -> ObjectBuilder {
    string_schema().format(Some(SchemaFormat::KnownFormat(KnownFormat::DateTime)))
}

fn nullable_datetime_string() -> ObjectBuilder {
    nullable_string().format(Some(SchemaFormat::KnownFormat(KnownFormat::DateTime)))
}

fn kind_string() -> ObjectBuilder {
    string_schema().pattern(Some(KIND_PATTERN))
}

fn bool_schema() -> ObjectBuilder {
    ObjectBuilder::new().schema_type(Type::Boolean)
}

fn nonneg_int() -> ObjectBuilder {
    ObjectBuilder::new()
        .schema_type(Type::Integer)
        .minimum(Some(0i64))
}

fn closed_object() -> ObjectBuilder {
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .additional_properties(Some(AdditionalProperties::FreeForm(false)))
}

fn null_schema() -> ObjectBuilder {
    ObjectBuilder::new().schema_type(Type::Null)
}

fn role_ref() -> Ref {
    Ref::from_schema_name("AccountRole")
}

fn locale_ref() -> Ref {
    Ref::from_schema_name("AccountLocale")
}

fn problem_ref() -> Ref {
    Ref::from_schema_name("ProblemDetails")
}

fn problem_response(description: &str) -> Response {
    ResponseBuilder::new()
        .description(description)
        .content(PROBLEM_JSON, Content::new(Some(problem_ref())))
        .build()
}

fn problem_response_with_errors(description: &str, allowed_errors: &[&str]) -> Response {
    let schema = AllOfBuilder::new().item(problem_ref()).item(
        ObjectBuilder::new()
            .schema_type(Type::Object)
            .property(
                "error",
                string_schema().enum_values(Some(allowed_errors.iter().copied())),
            )
            .required("error"),
    );
    ResponseBuilder::new()
        .description(description)
        .content(PROBLEM_JSON, Content::new(Some(schema)))
        .build()
}

fn json_response(
    description: &str,
    schema: impl Into<utoipa::openapi::RefOr<utoipa::openapi::Schema>>,
) -> Response {
    ResponseBuilder::new()
        .description(description)
        .content("application/json", Content::new(Some(schema)))
        .build()
}

fn json_request_body(
    schema: impl Into<utoipa::openapi::RefOr<utoipa::openapi::Schema>>,
) -> utoipa::openapi::request_body::RequestBody {
    RequestBodyBuilder::new()
        .required(Some(Required::True))
        .content("application/json", Content::new(Some(schema)))
        .build()
}

fn standard_error_responses(responses: ResponsesBuilder) -> ResponsesBuilder {
    responses
        .response("400", problem_response("Invalid request"))
        .response("401", problem_response("Valid active account required"))
        .response(
            "403",
            problem_response("Current database capability or resource scope required"),
        )
        .response(
            "503",
            problem_response("Unavailable; no success is implied"),
        )
}

fn invitation_error_responses(
    responses: ResponsesBuilder,
    conflict_response: Response,
    include_rate_and_gateway: bool,
) -> ResponsesBuilder {
    let builder = responses
        .response(
            "400",
            problem_response_with_errors("Invalid invitation request", &["invalid_request"]),
        )
        .response(
            "401",
            problem_response_with_errors(
                "Current authenticated account required",
                &["authentication_required"],
            ),
        )
        .response(
            "403",
            problem_response_with_errors(
                "Current invitation authority, resource scope and an approved origin are required",
                &["permission_required", "origin_not_allowed"],
            ),
        )
        .response("409", conflict_response)
        .response(
            "413",
            problem_response_with_errors("Request exceeds 16 KiB", &["request_too_large"]),
        )
        .response(
            "415",
            problem_response_with_errors("A JSON content type is required", &["json_required"]),
        );
    let builder = if include_rate_and_gateway {
        builder
            .response(
                "429",
                json_response(
                    "Durable invitation rate limit reached.",
                    closed_object()
                        .property("status", string_schema().enum_values(Some(["throttled"])))
                        .required("status"),
                ),
            )
            .response(
                "502",
                json_response(
                    "Delivery could not be confirmed.",
                    closed_object()
                        .property("status", string_schema().enum_values(Some(["failed"])))
                        .property("invitation_id", uuid_string())
                        .required("status")
                        .required("invitation_id"),
                ),
            )
    } else {
        builder
    };
    builder.response(
        "503",
        problem_response_with_errors(
            "Invitation delivery is disabled or unavailable",
            &["invitations_disabled", "service_unavailable"],
        ),
    )
}

fn uuid_path_param(name: &str) -> utoipa::openapi::path::Parameter {
    ParameterBuilder::new()
        .name(name)
        .parameter_in(ParameterIn::Path)
        .required(Required::True)
        .schema(Some(uuid_string()))
        .build()
}

fn deletion_completed_receipt() -> ObjectBuilder {
    closed_object()
        .property("operation_id", uuid_string())
        .property("kind", kind_string())
        .property("id", uuid_string())
        .property("status", string_schema().enum_values(Some(["completed"])))
        .required("operation_id")
        .required("kind")
        .required("id")
        .required("status")
}

fn deletion_incomplete_receipt() -> ObjectBuilder {
    closed_object()
        .property("operation_id", uuid_string())
        .property("kind", kind_string())
        .property("id", uuid_string())
        .property(
            "status",
            string_schema().enum_values(Some(["pending", "failed"])),
        )
        .required("operation_id")
        .required("kind")
        .required("id")
        .required("status")
}

fn account_me_response_schema() -> ObjectBuilder {
    let profile = closed_object()
        .property("id", uuid_string())
        .property(
            "luminovia_user_id",
            string_schema().pattern(Some(ME_USER_ID_PATTERN)),
        )
        .property("display_name", string_schema().max_length(Some(120)))
        .property("bio_de", string_schema().max_length(Some(4000)))
        .property("bio_en", string_schema().max_length(Some(4000)))
        .property("phone", nullable_string().max_length(Some(50)))
        .property("time_zone", string_schema())
        .property("locale", locale_ref())
        .property("active", bool_schema())
        .property("created_at", datetime_string())
        .property("email", nullable_email_string())
        .required("id")
        .required("luminovia_user_id")
        .required("display_name")
        .required("bio_de")
        .required("bio_en")
        .required("phone")
        .required("time_zone")
        .required("locale")
        .required("active")
        .required("created_at")
        .required("email");
    closed_object()
        .property("profile", profile)
        .property("roles", ArrayBuilder::new().items(role_ref()))
        .property("permissions", ArrayBuilder::new().items(string_schema()))
        .required("profile")
        .required("roles")
        .required("permissions")
}

fn account_directory_item_schema() -> ObjectBuilder {
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .property("id", uuid_string())
        .property(
            "luminovia_user_id",
            string_schema()
                .pattern(Some(DIRECTORY_USER_ID_PATTERN))
                .description(Some(
                    "Stable display reference; not an account lookup or authorization credential.",
                )),
        )
        .property("display_name", string_schema())
        .property("email", email_string())
        .property("active", bool_schema())
        .property("locale", string_schema())
        .property("time_zone", string_schema())
        .property("created_at", datetime_string())
        .property("can_assign_roles", bool_schema())
        .property("can_change_active", bool_schema())
        .property("roles", ArrayBuilder::new().items(role_ref()))
        .property("email_confirmed_at", nullable_datetime_string())
        .property("last_sign_in_at", nullable_datetime_string())
        .property("invite_status", nullable_string())
        .property("invite_sent_at", nullable_datetime_string())
        .property("setup_pending", bool_schema())
        .property("can_resend_setup", bool_schema())
        .required("id")
        .required("luminovia_user_id")
        .required("display_name")
        .required("email")
        .required("active")
        .required("locale")
        .required("time_zone")
        .required("created_at")
        .required("can_assign_roles")
        .required("can_change_active")
        .required("roles")
}

fn account_created_receipt_schema() -> ObjectBuilder {
    closed_object()
        .property("status", string_schema().enum_values(Some(["created"])))
        .property("creation_id", uuid_string())
        .property("user_id", uuid_string())
        .property(
            "access_email",
            string_schema().enum_values(Some(["requested", "failed"])),
        )
        .required("status")
        .required("creation_id")
        .required("user_id")
}

fn invitation_delivery_receipt_schema() -> AnyOfBuilder {
    AnyOfBuilder::new()
        .item(
            closed_object()
                .property(
                    "status",
                    string_schema().enum_values(Some(["sent", "already_sent", "failed"])),
                )
                .property("invitation_id", uuid_string())
                .required("status")
                .required("invitation_id"),
        )
        .item(
            closed_object()
                .property("status", string_schema().enum_values(Some(["in_progress"])))
                .property("invitation_id", uuid_string())
                .required("status"),
        )
}

fn deletion_confirm_operation(operation_id: &str) -> Operation {
    let body = closed_object()
        .property("plan_id", uuid_string())
        .property("request_id", uuid_string())
        .property(
            "confirmation",
            string_schema().enum_values(Some(["DELETE"])),
        )
        .required("plan_id")
        .required("request_id")
        .required("confirmation");
    let responses = standard_error_responses(
        ResponsesBuilder::new()
            .response(
                "200",
                json_response("Confirmed server result", deletion_completed_receipt()),
            )
            .response(
                "202",
                json_response(
                    "Deletion remains incomplete; the operation ID can be used to resume it.",
                    deletion_incomplete_receipt(),
                ),
            ),
    )
    .response(
        "409",
        problem_response("Plan expired, scope changed or dependencies conflict"),
    );
    OperationBuilder::new()
        .operation_id(Some(operation_id))
        .summary(Some(
            "Confirm an unexpired actor-bound plan; no trash, undo or optimistic success",
        ))
        .request_body(Some(json_request_body(body)))
        .responses(responses.build())
        .build()
}

fn build_paths() -> utoipa::openapi::Paths {
    let deletion_access_get = OperationBuilder::new()
        .operation_id(Some("deletionAccess"))
        .summary(Some(
            "Current typed permanent-deletion capabilities; no private content",
        ))
        .responses(
            standard_error_responses(
                ResponsesBuilder::new().response(
                    "200",
                    json_response(
                        "Confirmed server result",
                        closed_object()
                            .property("can_admin", bool_schema())
                            .property("kinds", ArrayBuilder::new().items(kind_string()))
                            .required("can_admin")
                            .required("kinds"),
                    ),
                ),
            )
            .build(),
        )
        .build();

    let deletion_resources_get = OperationBuilder::new()
        .operation_id(Some("deletionResources"))
        .summary(Some(
            "Authorised metadata targets; companies see only current own jobs",
        ))
        .parameter(
            ParameterBuilder::new()
                .name("kind")
                .parameter_in(ParameterIn::Query)
                .required(Required::True)
                .schema(Some(kind_string()))
                .build(),
        )
        .parameter(
            ParameterBuilder::new()
                .name("q")
                .parameter_in(ParameterIn::Query)
                .required(Required::False)
                .schema(Some(string_schema().max_length(Some(120))))
                .build(),
        )
        .parameter(
            ParameterBuilder::new()
                .name("cursor")
                .parameter_in(ParameterIn::Query)
                .required(Required::False)
                .schema(Some(uuid_string()))
                .build(),
        )
        .parameter(
            ParameterBuilder::new()
                .name("limit")
                .parameter_in(ParameterIn::Query)
                .required(Required::False)
                .schema(Some(
                    ObjectBuilder::new()
                        .schema_type(Type::Integer)
                        .minimum(Some(1i64))
                        .maximum(Some(100i64))
                        .default(Some(json!(25))),
                ))
                .build(),
        )
        .responses(
            standard_error_responses(
                ResponsesBuilder::new().response(
                    "200",
                    json_response(
                        "Confirmed server result",
                        closed_object()
                            .property(
                                "items",
                                ArrayBuilder::new().max_items(Some(100)).items(
                                    closed_object()
                                        .property("id", uuid_string())
                                        .property("kind", kind_string())
                                        .property("label", string_schema())
                                        .property("owner_label", nullable_string())
                                        .property("can_delete", bool_schema())
                                        .required("id")
                                        .required("kind")
                                        .required("label")
                                        .required("owner_label")
                                        .required("can_delete"),
                                ),
                            )
                            .property("next_cursor", nullable_uuid_string())
                            .required("items")
                            .required("next_cursor"),
                    ),
                ),
            )
            .build(),
        )
        .build();

    let deletion_preview_post = OperationBuilder::new()
        .operation_id(Some("deletionPreview"))
        .summary(Some(
            "Review exact target, dependency counts and blockers before irreversible confirmation",
        ))
        .description(Some(
            "For eligible organisation contacts, use contact_reassignment to review replacement options. Apply the choice through the native reassign_organisation_contact RPC, then request a fresh deletion preview.",
        ))
        .request_body(Some(json_request_body(
            closed_object()
                .property("kind", kind_string())
                .property("id", uuid_string())
                .required("kind")
                .required("id"),
        )))
        .responses(
            standard_error_responses(ResponsesBuilder::new().response(
                "200",
                json_response(
                    "Confirmed server result",
                    closed_object()
                        .property("id", uuid_string())
                        .property("kind", kind_string())
                        .property("label", string_schema())
                        .property("plan_id", uuid_string())
                        .property(
                            "counts",
                            ObjectBuilder::new()
                                .schema_type(Type::Object)
                                .additional_properties(Some(AdditionalProperties::from(
                                    nonneg_int(),
                                ))),
                        )
                        .property(
                            "blockers",
                            ArrayBuilder::new().items(
                                closed_object()
                                    .property("code", string_schema())
                                    .property("kind", string_schema())
                                    .property("count", nonneg_int())
                                    .required("code")
                                    .required("kind")
                                    .required("count"),
                            ),
                        )
                        .property("can_confirm", bool_schema())
                        .property("expires_at", datetime_string())
                        .property(
                            "course_reference_links",
                            closed_object()
                                .description(Some(
                                    "Links to independent cases that the current operator can review separately.",
                                ))
                                .property(
                                    "support_ticket_ids",
                                    ArrayBuilder::new().max_items(Some(5)).items(uuid_string()),
                                )
                                .property("enquiry_id", nullable_uuid_string())
                                .required("support_ticket_ids")
                                .required("enquiry_id"),
                        )
                        .property(
                            "contact_reassignment",
                            closed_object()
                                .description(Some(
                                    "An eligible organisation_contact preview includes the affected direct links and up to 100 active replacement contacts from the same company. has_more indicates additional eligible contacts. Page or search further names through deletion_contact_choices with this plan ID.",
                                ))
                                .property("course_count", nonneg_int())
                                .property("company_default_count", nonneg_int())
                                .property(
                                    "replacements",
                                    ArrayBuilder::new().max_items(Some(100)).items(
                                        closed_object()
                                            .property("id", uuid_string())
                                            .property("name", string_schema())
                                            .required("id")
                                            .required("name"),
                                    ),
                                )
                                .property("has_more", bool_schema())
                                .required("course_count")
                                .required("company_default_count")
                                .required("replacements")
                                .required("has_more"),
                        )
                        .required("id")
                        .required("kind")
                        .required("label")
                        .required("plan_id")
                        .required("counts")
                        .required("blockers")
                        .required("can_confirm")
                        .required("expires_at"),
                ),
            ))
            .response("409", problem_response("Target or dependency conflict"))
            .build(),
        )
        .build();

    let deletion_operations_get = OperationBuilder::new()
        .operation_id(Some("deletionOperations"))
        .summary(Some(
            "Recover currently authorised incomplete deletion receipts after reload",
        ))
        .responses(
            standard_error_responses(
                ResponsesBuilder::new().response(
                    "200",
                    json_response(
                        "Confirmed server result",
                        closed_object()
                            .property(
                                "items",
                                ArrayBuilder::new().items(
                                    closed_object()
                                        .property("operation_id", uuid_string())
                                        .property("kind", kind_string())
                                        .property("id", uuid_string())
                                        .property(
                                            "status",
                                            string_schema().enum_values(Some([
                                                "pending",
                                                "failed",
                                                "completed",
                                            ])),
                                        )
                                        .required("operation_id")
                                        .required("kind")
                                        .required("id")
                                        .required("status"),
                                ),
                            )
                            .required("items"),
                    ),
                ),
            )
            .build(),
        )
        .build();

    let deletion_resume_post = OperationBuilder::new()
        .operation_id(Some("deletionResume"))
        .summary(Some(
            "Resume a confirmed operation under current caller permissions and assurance",
        ))
        .parameter(uuid_path_param("id"))
        .request_body(Some(json_request_body(closed_object())))
        .responses(
            standard_error_responses(
                ResponsesBuilder::new()
                    .response(
                        "200",
                        json_response("Confirmed server result", deletion_completed_receipt()),
                    )
                    .response(
                        "202",
                        json_response(
                            "Deletion remains incomplete; the operation ID can be used to resume it.",
                            deletion_incomplete_receipt(),
                        ),
                    ),
            )
            .response("409", problem_response("Dependency conflict"))
            .build(),
        )
        .build();

    let me_get = OperationBuilder::new()
        .operation_id(Some("accountMe"))
        .summary(Some("Own profile, roles and permissions"))
        .responses(
            standard_error_responses(ResponsesBuilder::new().response(
                "200",
                json_response("Confirmed server result", account_me_response_schema()),
            ))
            .build(),
        )
        .build();

    let me_patch = OperationBuilder::new()
        .operation_id(Some("saveOwnAccount"))
        .summary(Some("Edit own non-privileged profile fields"))
        .request_body(Some(json_request_body(
            closed_object()
                .property(
                    "display_name",
                    string_schema().min_length(Some(1)).max_length(Some(120)),
                )
                .property("bio_de", string_schema().max_length(Some(4000)))
                .property("bio_en", string_schema().max_length(Some(4000)))
                .property("phone", nullable_string().max_length(Some(50)))
                .property("time_zone", string_schema())
                .property("locale", locale_ref()),
        )))
        .responses(
            standard_error_responses(ResponsesBuilder::new().response(
                "200",
                json_response("Confirmed server result", account_me_response_schema()),
            ))
            .build(),
        )
        .build();

    let users_post = OperationBuilder::new()
        .summary(Some("Create an individual account without sending email"))
        .description(Some(
            "Requires current account and role administration. A company contact requires an organisation. A participant can optionally receive a pending company link and a class in that company while Premium is active. The participant must accept the company link. This action does not enrol the participant in a course. Passwords must contain 8–128 characters, including uppercase and lowercase letters, a digit and one of the symbols configured by Supabase Auth. The password is transient and is never returned or stored in the creation request.",
        ))
        .request_body(Some(json_request_body(
            closed_object()
                .property("email", email_string().max_length(Some(254)))
                .property(
                    "display_name",
                    string_schema().min_length(Some(1)).max_length(Some(120)),
                )
                .property(
                    "password",
                    string_schema()
                        .min_length(Some(8))
                        .max_length(Some(128))
                        .pattern(Some(PASSWORD_PATTERN))
                        .write_only(true),
                )
                .property("role", role_ref())
                .property("organisation_id", nullable_uuid_string())
                .property(
                    "class_id",
                    nullable_uuid_string().description(Some(
                        "Optional for a participant with an organisation. The class must belong to that organisation.",
                    )),
                )
                .property("idempotency_key", uuid_string())
                .required("email")
                .required("display_name")
                .required("password")
                .required("role")
                .required("idempotency_key"),
        )))
        .responses(
            standard_error_responses(
                ResponsesBuilder::new()
                    .response(
                        "200",
                        json_response("Confirmed server result", account_created_receipt_schema()),
                    )
                    .response(
                        "201",
                        json_response("Confirmed server result", account_created_receipt_schema()),
                    ),
            )
            .response(
                "409",
                ResponseBuilder::new()
                    .description(
                        "The creation request is already running, failed, or its details changed.",
                    )
                    .content(
                        "application/json",
                        Content::new(Some(
                            AnyOfBuilder::new()
                                .item(
                                    closed_object()
                                        .property(
                                            "status",
                                            string_schema()
                                                .enum_values(Some(["in_progress", "failed"])),
                                        )
                                        .property("creation_id", uuid_string())
                                        .property("user_id", nullable_uuid_string())
                                        .required("status")
                                        .required("creation_id")
                                        .required("user_id"),
                                )
                                .item(
                                    closed_object()
                                        .property(
                                            "error",
                                            string_schema().enum_values(Some(["invalid_request"])),
                                        )
                                        .required("error"),
                                ),
                        )),
                    )
                    .content(PROBLEM_JSON, Content::new(Some(problem_ref())))
                    .build(),
            )
            .response(
                "502",
                problem_response("Account creation was not confirmed; no invitation was sent"),
            )
            .build(),
        )
        .build();

    let users_get = OperationBuilder::new()
        .operation_id(Some("listAccounts"))
        .summary(Some("Capability-authorised account directory"))
        .description(Some(
            "Requires the current users.manage capability and returns a bounded account projection. Search by name or email, or use a complete Luminovia User ID or account UUID for an exact match. Account identifiers do not grant permission.",
        ))
        .parameter(
            ParameterBuilder::new()
                .name("q")
                .parameter_in(ParameterIn::Query)
                .required(Required::False)
                .description(Some(
                    "Name, email, complete Luminovia User ID, or account UUID.",
                ))
                .schema(Some(string_schema().max_length(Some(120))))
                .build(),
        )
        .parameter(
            ParameterBuilder::new()
                .name("limit")
                .parameter_in(ParameterIn::Query)
                .required(Required::False)
                .schema(Some(
                    ObjectBuilder::new()
                        .schema_type(Type::Integer)
                        .minimum(Some(1i64))
                        .maximum(Some(100i64))
                        .default(Some(json!(50))),
                ))
                .build(),
        )
        .parameter(
            ParameterBuilder::new()
                .name("offset")
                .parameter_in(ParameterIn::Query)
                .required(Required::False)
                .schema(Some(
                    ObjectBuilder::new()
                        .schema_type(Type::Integer)
                        .minimum(Some(0i64))
                        .maximum(Some(100_000i64))
                        .default(Some(json!(0))),
                ))
                .build(),
        )
        .responses(
            standard_error_responses(ResponsesBuilder::new().response(
                "200",
                json_response(
                    "Confirmed server result",
                    ObjectBuilder::new()
                        .schema_type(Type::Object)
                        .property(
                            "items",
                            ArrayBuilder::new()
                                .items(Ref::from_schema_name("AccountDirectoryItem")),
                        )
                        .property("total", nonneg_int())
                        .property(
                            "limit",
                            ObjectBuilder::new()
                                .schema_type(Type::Integer)
                                .minimum(Some(1i64))
                                .maximum(Some(100i64)),
                        )
                        .property("offset", nonneg_int())
                        .required("items")
                        .required("total")
                        .required("limit")
                        .required("offset"),
                ),
            ))
            .build(),
        )
        .build();

    let roles_get = OperationBuilder::new()
        .operation_id(Some("accountRoleCatalog"))
        .summary(Some(
            "Read available roles and current database capabilities",
        ))
        .responses(
            standard_error_responses(
                ResponsesBuilder::new().response(
                    "200",
                    json_response(
                        "Confirmed server result",
                        ArrayBuilder::new().max_items(Some(7)).items(
                            closed_object()
                                .property("role", role_ref())
                                .property("permissions", ArrayBuilder::new().items(string_schema()))
                                .property("assignable", bool_schema())
                                .required("role")
                                .required("permissions")
                                .required("assignable"),
                        ),
                    ),
                ),
            )
            .build(),
        )
        .build();

    let user_roles_put = OperationBuilder::new()
        .operation_id(Some("setAccountRoles"))
        .summary(Some("Audited role assignment; self/last-admin protection"))
        .description(Some(
            "Save the explicit roles for this account. Include the last-read expected_roles to reject a conflicting change. On HTTP 409, reload the account and review the proposed roles before retrying. Internal administrators can change their own administration, management, lecturer, participant and company roles, subject to the last-admin and active-teaching checks. Management can assign eligible roles to subordinate accounts. An optional subordinate participant placement is saved with the role change. New company links require the participant's acceptance and do not create a course enrolment.",
        ))
        .parameter(uuid_path_param("id"))
        .request_body(Some(json_request_body(
            closed_object()
                .property(
                    "roles",
                    ArrayBuilder::new()
                        .min_items(Some(1))
                        .max_items(Some(7))
                        .items(role_ref()),
                )
                .property(
                    "expected_roles",
                    ArrayBuilder::new()
                        .max_items(Some(7))
                        .description(Some(
                            "Optional current role set observed before editing. Order does not affect the comparison.",
                        ))
                        .items(role_ref()),
                )
                .property(
                    "organisation_id",
                    uuid_string().description(Some(
                        "For company conversion, atomically assign the client role and this authorised organisation.",
                    )),
                )
                .property(
                    "participant_placement",
                    closed_object()
                        .property("organisation_id", uuid_string())
                        .property("class_id", nullable_uuid_string())
                        .required("organisation_id"),
                )
                .required("roles"),
        )))
        .responses(
            standard_error_responses(ResponsesBuilder::new().response(
                "200",
                json_response(
                    "Confirmed server result",
                    AnyOfBuilder::new()
                        .item(
                            closed_object()
                                .property("id", uuid_string())
                                .property(
                                    "roles",
                                    ArrayBuilder::new()
                                        .min_items(Some(1))
                                        .max_items(Some(7))
                                        .items(role_ref()),
                                )
                                .required("id")
                                .required("roles"),
                        )
                        .item(null_schema()),
                ),
            ))
            .response(
                "409",
                problem_response_with_errors(
                    "Account roles changed since review. No change was saved.",
                    &["account_access_conflict"],
                ),
            )
            .build(),
        )
        .build();

    let user_status_patch = OperationBuilder::new()
        .operation_id(Some("setAccountStatus"))
        .summary(Some(
            "Reversible activation/suspension; self/last-admin protection",
        ))
        .parameter(uuid_path_param("id"))
        .request_body(Some(json_request_body(
            closed_object()
                .property("active", bool_schema())
                .required("active"),
        )))
        .responses(
            standard_error_responses(ResponsesBuilder::new().response(
                "200",
                json_response("Confirmed server result", null_schema()),
            ))
            .build(),
        )
        .build();

    let assign_org_put = OperationBuilder::new()
        .operation_id(Some("assignClientOrganisation"))
        .summary(Some("Grant a manageable client scoped organisation access"))
        .parameter(uuid_path_param("id"))
        .parameter(uuid_path_param("organisationId"))
        .responses(
            standard_error_responses(ResponsesBuilder::new().response(
                "200",
                json_response("Confirmed server result", null_schema()),
            ))
            .build(),
        )
        .build();

    let revoke_org_delete = OperationBuilder::new()
        .operation_id(Some("revokeClientOrganisation"))
        .summary(Some(
            "Revoke organisation access immediately without deleting historical records",
        ))
        .parameter(uuid_path_param("id"))
        .parameter(uuid_path_param("organisationId"))
        .responses(
            standard_error_responses(ResponsesBuilder::new().response(
                "200",
                json_response("Confirmed server result", null_schema()),
            ))
            .build(),
        )
        .build();

    let invitations_post = OperationBuilder::new()
        .operation_id(Some("inviteAccount"))
        .summary(Some(
            "Idempotent captured/approved email invitation; authoritative role and optional client organisation",
        ))
        .description(Some(
            "Requires current user and role-management authority. Omit role to invite a lecturer. Only a client invitation may name an organisation, which requires additional authority. Company participant invitations have their own operation. Repeat the original request with the same key to check its result. A retained failed status does not send another email.",
        ))
        .request_body(Some(json_request_body(
            AnyOfBuilder::new()
                .item(
                    closed_object()
                        .property("email", email_string().max_length(Some(254)))
                        .property("display_name", string_schema().max_length(Some(120)))
                        .property("idempotency_key", uuid_string())
                        .property("role", string_schema().enum_values(Some(["client"])))
                        .property(
                            "organisation_id",
                            AnyOfBuilder::new()
                                .description(Some(
                                    "An optional active organisation. The current inviter must be allowed to manage the association.",
                                ))
                                .item(uuid_string())
                                .item(null_schema()),
                        )
                        .required("email")
                        .required("role")
                        .required("idempotency_key"),
                )
                .item(
                    closed_object()
                        .property("email", email_string().max_length(Some(254)))
                        .property("display_name", string_schema().max_length(Some(120)))
                        .property("idempotency_key", uuid_string())
                        .property(
                            "role",
                            string_schema()
                                .enum_values(Some([
                                    "admin",
                                    "management",
                                    "senior_lecturer",
                                    "lecturer",
                                    "guest",
                                ]))
                                .default(Some(json!("lecturer"))),
                        )
                        .property("organisation_id", null_schema())
                        .required("email")
                        .required("idempotency_key"),
                ),
        )))
        .responses(
            invitation_error_responses(
                ResponsesBuilder::new().response(
                    "200",
                    json_response(
                        "Delivery result or retained reservation status.",
                        invitation_delivery_receipt_schema(),
                    ),
                ),
                json_response(
                    "Request identity reused for a different invitation.",
                    closed_object()
                        .property(
                            "status",
                            string_schema().enum_values(Some(["idempotency_conflict"])),
                        )
                        .property("invitation_id", uuid_string())
                        .required("status"),
                ),
                true,
            )
            .build(),
        )
        .build();

    let invitation_retry_post = OperationBuilder::new()
        .operation_id(Some("retryAccountInvitationDelivery"))
        .summary(Some(
            "Send a new linked invitation after a definite Auth rejection",
        ))
        .description(Some(
            "Requires current mail and account-role administration. The existing invitation fixes its assigned role, name, organisation and class, when applicable. Use the original address or a corrected address and a stable request key. A provider-ambiguous delivery cannot be retried.",
        ))
        .parameter(uuid_path_param("id"))
        .request_body(Some(json_request_body(
            closed_object()
                .property("email", email_string().max_length(Some(254)))
                .property("display_name", string_schema().max_length(Some(120)))
                .property("idempotency_key", uuid_string())
                .required("email")
                .required("display_name")
                .required("idempotency_key"),
        )))
        .responses(
            invitation_error_responses(
                ResponsesBuilder::new().response(
                    "200",
                    json_response(
                        "Confirmed server result",
                        invitation_delivery_receipt_schema(),
                    ),
                ),
                json_response(
                    "A different retry or active invitation already exists.",
                    closed_object()
                        .property(
                            "status",
                            string_schema().enum_values(Some(["idempotency_conflict"])),
                        )
                        .property("invitation_id", uuid_string())
                        .required("status"),
                ),
                true,
            )
            .build(),
        )
        .build();

    let company_participant_invitations_post = OperationBuilder::new()
        .operation_id(Some("inviteCompanyParticipant"))
        .summary(Some(
            "Request a company-scoped participant-only invitation; no role or account lookup is exposed",
        ))
        .description(Some(
            "Requires current invitation authority for the specified company while Premium is active. The optional class must belong to that company and is retained with the company link. Requested acknowledges the submission without confirming account existence or delivery. Repeat the original fields with the same key.",
        ))
        .request_body(Some(json_request_body(
            closed_object()
                .property("email", email_string().max_length(Some(254)))
                .property(
                    "display_name",
                    string_schema()
                        .min_length(Some(1))
                        .max_length(Some(120))
                        .pattern(Some(NON_WHITESPACE_PATTERN)),
                )
                .property("idempotency_key", uuid_string())
                .property("organisation_id", uuid_string())
                .property("class_id", uuid_string())
                .required("email")
                .required("idempotency_key")
                .required("display_name")
                .required("organisation_id"),
        )))
        .responses(
            invitation_error_responses(
                ResponsesBuilder::new().response(
                    "202",
                    json_response(
                        "Confirmed server result",
                        closed_object()
                            .property("status", string_schema().enum_values(Some(["requested"])))
                            .required("status"),
                    ),
                ),
                problem_response_with_errors(
                    "The same request key was used with different fields",
                    &["invalid_request"],
                ),
                false,
            )
            .build(),
        )
        .build();

    PathsBuilder::new()
        .path(
            "/v1/deletions/access",
            PathItemBuilder::new()
                .operation(HttpMethod::Get, deletion_access_get)
                .build(),
        )
        .path(
            "/v1/deletions/resources",
            PathItemBuilder::new()
                .operation(HttpMethod::Get, deletion_resources_get)
                .build(),
        )
        .path(
            "/v1/deletions/preview",
            PathItemBuilder::new()
                .operation(HttpMethod::Post, deletion_preview_post)
                .build(),
        )
        .path(
            "/v1/deletions/confirm",
            PathItemBuilder::new()
                .operation(
                    HttpMethod::Post,
                    deletion_confirm_operation("deletionConfirm"),
                )
                .operation(
                    HttpMethod::Delete,
                    deletion_confirm_operation("deleteConfirmedResource"),
                )
                .build(),
        )
        .path(
            "/v1/deletions/operations",
            PathItemBuilder::new()
                .operation(HttpMethod::Get, deletion_operations_get)
                .build(),
        )
        .path(
            "/v1/deletions/operations/{id}",
            PathItemBuilder::new()
                .operation(HttpMethod::Post, deletion_resume_post)
                .build(),
        )
        .path(
            "/v1/me",
            PathItemBuilder::new()
                .operation(HttpMethod::Get, me_get)
                .operation(HttpMethod::Patch, me_patch)
                .build(),
        )
        .path(
            "/v1/users",
            PathItemBuilder::new()
                .operation(HttpMethod::Post, users_post)
                .operation(HttpMethod::Get, users_get)
                .build(),
        )
        .path(
            "/v1/roles",
            PathItemBuilder::new()
                .operation(HttpMethod::Get, roles_get)
                .build(),
        )
        .path(
            "/v1/users/{id}/roles",
            PathItemBuilder::new()
                .operation(HttpMethod::Put, user_roles_put)
                .build(),
        )
        .path(
            "/v1/users/{id}/status",
            PathItemBuilder::new()
                .operation(HttpMethod::Patch, user_status_patch)
                .build(),
        )
        .path(
            "/v1/users/{id}/organisations/{organisationId}",
            PathItemBuilder::new()
                .operation(HttpMethod::Put, assign_org_put)
                .operation(HttpMethod::Delete, revoke_org_delete)
                .build(),
        )
        .path(
            "/v1/invitations",
            PathItemBuilder::new()
                .operation(HttpMethod::Post, invitations_post)
                .build(),
        )
        .path(
            "/v1/invitations/{id}/retry",
            PathItemBuilder::new()
                .operation(HttpMethod::Post, invitation_retry_post)
                .build(),
        )
        .path(
            "/v1/company-participant-invitations",
            PathItemBuilder::new()
                .operation(HttpMethod::Post, company_participant_invitations_post)
                .build(),
        )
        .build()
}

/// Build the OpenAPI 3.1.0 document for the Account HTTP facade.
pub fn document() -> OpenApi {
    let info = InfoBuilder::new()
        .title("Luminovia Account API")
        .version("1.1.0")
        .description(Some(
            "Bearer-authenticated account API. Admin operations require current database capabilities and active-account status. Course/job/chat/wiki/files/reviews/finance use the same JWT through Supabase /rest/v1/rpc and the authenticated files function; see API_REFERENCE.md. Payments are tracking records and do not transfer money.",
        ))
        .build();

    let components = ComponentsBuilder::new()
        .schema_from::<AccountRole>()
        .schema_from::<AccountLocale>()
        .schema_from::<ProblemDetails>()
        .schema("AccountDirectoryItem", account_directory_item_schema())
        .security_scheme(
            "bearerAuth",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .bearer_format("JWT")
                    .build(),
            ),
        )
        .security_scheme(
            "publicApiKey",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::with_description(
                "apikey",
                "Public Supabase key; never service-role credentials",
            ))),
        )
        .build();

    let security = SecurityRequirement::new("bearerAuth", std::iter::empty::<String>())
        .add("publicApiKey", std::iter::empty::<String>());

    OpenApi::builder()
        .openapi(OpenApiVersion::Version31)
        .info(info)
        .servers(Some([Server::new("/functions/v1/accounts")]))
        .security(Some([security]))
        .components(Some(components))
        .paths(build_paths())
        .build()
}

/// Return the Account OpenAPI document as a `serde_json::Value`.
pub fn document_value() -> serde_json::Value {
    serde_json::to_value(document()).unwrap_or(serde_json::Value::Null)
}

/// Return the cached JSON string of the Account OpenAPI document.
pub fn document_json() -> &'static str {
    static JSON: OnceLock<String> = OnceLock::new();
    JSON.get_or_init(|| serde_json::to_string(&document()).unwrap_or_else(|_| "{}".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn generates_complete_openapi_31_accounts_contract() {
        let doc = document_value();
        assert_eq!(doc["openapi"], "3.1.0");
        assert_eq!(doc["info"]["title"], "Luminovia Account API");
        assert_eq!(doc["info"]["version"], "1.1.0");
        assert_eq!(doc["servers"][0]["url"], "/functions/v1/accounts");
        assert!(doc["components"]["securitySchemes"]["bearerAuth"].is_object());
        assert!(doc["components"]["securitySchemes"]["publicApiKey"].is_object());
        assert!(doc["components"]["schemas"]["ProblemDetails"].is_object());

        let paths = doc["paths"].as_object().expect("paths object");
        assert_eq!(paths.len(), 15);
        let verbs: BTreeSet<&str> = ["get", "post", "put", "patch", "delete"]
            .into_iter()
            .collect();
        let mut op_count = 0usize;
        for (path, item) in paths {
            let map = item.as_object().expect("path item object");
            for key in map.keys() {
                assert!(
                    verbs.contains(key.as_str()),
                    "unexpected non-verb key {key} on {path}"
                );
                op_count += 1;
            }
        }
        assert_eq!(op_count, 19);

        let dir_item = &doc["components"]["schemas"]["AccountDirectoryItem"];
        assert!(dir_item.get("additionalProperties").is_none());
        let props = dir_item["properties"].as_object().expect("props");
        for extra in [
            "email_confirmed_at",
            "last_sign_in_at",
            "invite_status",
            "invite_sent_at",
            "setup_pending",
            "can_resend_setup",
        ] {
            assert!(props.contains_key(extra), "missing optional field {extra}");
        }
        assert_eq!(props.len(), 17);

        let inv_409 = &doc["paths"]["/v1/invitations"]["post"]["responses"]["409"]["content"];
        assert!(inv_409.get("application/json").is_some());
        let inv_400 = &doc["paths"]["/v1/invitations"]["post"]["responses"]["400"]["content"];
        assert!(inv_400.get(PROBLEM_JSON).is_some());
        let status_200 = &doc["paths"]["/v1/users/{id}/status"]["patch"]["responses"]["200"]["content"]
            ["application/json"]["schema"];
        assert_eq!(status_200["type"], "null");
    }
}
