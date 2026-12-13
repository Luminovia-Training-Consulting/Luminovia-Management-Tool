//! Optional, explicit Unix socket wiring. No owner URL, service key or
//! fallback to another credential source on a partial configuration.
use axum::http::HeaderValue;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use luminovia_backend::{
    identifiers::UserId,
    invoice_repository::{Assurance, InvoiceRepository, InvoiceSession},
};
use sqlx::postgres::PgConnectOptions;
use std::{
    ffi::OsString,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) enum Query {
    Personal(luminovia_backend::invoice_repository::PersonalRequest),
    Framework(luminovia_backend::invoice_repository::FrameworkRequest),
    Overview(bool),
    Preparation(luminovia_backend::invoice_repository::PreparationRequest),
    Exchange(luminovia_backend::invoice_repository::ExchangeRequest),
    Pricing(luminovia_backend::invoice_repository::PricingRequest),
    Work(luminovia_backend::invoice_repository::WorkRequest),
    Delivery(luminovia_backend::invoice_repository::DeliveryRequest),
    Training(luminovia_backend::invoice_repository::TrainingRequest),
    AssignmentExport(luminovia_backend::invoice_repository::AssignmentExport),
    Reconcile(luminovia_backend::invoice_repository::ReconcileRequest),
    Settlement(luminovia_backend::invoice_repository::SettlementRequest),
    Control(luminovia_backend::invoice_repository::ControlRequest),
    Learning(luminovia_backend::invoice_repository::LearningRequest),
    Analytics(luminovia_backend::invoice_repository::AnalyticsRequest),
    Staff(luminovia_backend::invoice_repository::StaffRequest),
    Forecast(luminovia_backend::forecast_wire::Forecast),
    Summary,
    Commission(luminovia_backend::invoice_repository::CommissionRequest),
    Earnings(luminovia_backend::invoice_repository::EarningsRequest),
    Timeline(luminovia_backend::invoice_repository::PaymentRequest),
    Records(Box<luminovia_backend::invoice_repository::RecordRequest>),
}

pub(super) async fn connect(
    config: [Option<OsString>; 4],
) -> Result<InvoiceRepository, &'static str> {
    let invalid = "Invalid invoice database configuration";
    let [Some(socket), Some(database), Some(login), Some(file)] = config else {
        return Err(invalid);
    };
    let socket = PathBuf::from(socket);
    let file = PathBuf::from(file);
    let db = database.to_str().ok_or(invalid)?;
    let user = login.to_str().ok_or(invalid)?;
    if !socket.is_absolute()
        || !socket.is_dir()
        || !file.is_absolute()
        || !file.is_file()
        || [db, user].iter().any(|name| {
            name.is_empty()
                || name.len() > 63
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    {
        return Err(invalid);
    }
    let metadata = file.metadata().map_err(|_| invalid)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(invalid);
        }
    }
    if metadata.len() > 4098 {
        return Err(invalid);
    }
    let pwd = std::fs::read_to_string(file).map_err(|_| invalid)?;
    let password = pwd.trim_end_matches(['\n', '\r']);
    if password.is_empty() || password.len() > 4096 || password.contains(['\n', '\r', '\0']) {
        return Err(invalid);
    }
    let options = PgConnectOptions::new_without_pgpass()
        .socket(socket)
        .port(5432)
        .username(user)
        .database(db)
        .password(password);
    InvoiceRepository::connect(options, 2)
        .await
        .map_err(|_| "Could not initialize invoice database reader")
}

#[derive(serde::Deserialize)]
struct Identity {
    id: String,
    role: String,
    aud: String,
    is_anonymous: bool,
}
#[derive(serde::Deserialize)]
struct Claims {
    sub: String,
    role: String,
    aud: String,
    aal: Assurance,
    session_id: String,
    iss: String,
    exp: u64,
}

// This decoder must only be called after GoTrue accepts this same token.
// It binds the signed scope to the verified account and configured issuer.
pub(super) fn verified_session(
    header: &HeaderValue,
    body: &[u8],
    issuer: &str,
) -> Option<InvoiceSession> {
    let user: Identity = serde_json::from_slice(body).ok()?;
    if user.is_anonymous || user.role != "authenticated" || user.aud != "authenticated" {
        return None;
    }
    let actor = user.id.parse::<UserId>().ok()?;
    let token = header.to_str().ok()?.split_once(' ')?.1;
    let mut parts = token.split('.');
    let head = parts.next()?;
    let payload = parts.next()?;
    let sig = parts.next()?;
    if parts.next().is_some() || head.is_empty() || sig.is_empty() {
        return None;
    }
    let claims: Claims = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
    if claims.sub.parse::<UserId>().ok()? != actor
        || claims.iss != issuer
        || claims.role != user.role
        || claims.aud != user.aud
        || claims.exp <= SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs()
    {
        return None;
    }
    Some(InvoiceSession {
        actor,
        session_id: claims.session_id,
        assurance: claims.aal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    const ID: &str = "00000000-0000-4000-8000-000000000001";
    const ISSUER: &str = "https://cms.example.invalid/backend/auth/v1";
    fn session(change: Value, user_change: Value) -> Option<InvoiceSession> {
        let mut claims = json!({"sub":ID,"iss":ISSUER,"aud":"authenticated","role":"authenticated","session_id":ID,"exp":4102444800u64,"aal":"aal2"});
        let mut user =
            json!({"id":ID,"aud":"authenticated","role":"authenticated","is_anonymous":false});
        claims.as_object_mut()?.extend(change.as_object()?.clone());
        user.as_object_mut()?
            .extend(user_change.as_object()?.clone());
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).ok()?);
        let token = HeaderValue::from_str(&format!("Bearer fixture.{payload}.signature")).ok()?;
        verified_session(&token, &serde_json::to_vec(&user).ok()?, ISSUER)
    }

    #[test]
    fn binds_verified_account_to_session_and_assurance() {
        for aal in ["aal1", "aal2"] {
            let result = session(json!({"aal":aal}), json!({})).unwrap();
            assert_eq!(result.actor.to_string(), ID);
            assert_eq!(result.session_id, ID);
            assert_eq!(json!(result.assurance), aal);
        }
        for change in [
            json!({"sub":"00000000-0000-4000-8000-000000000002"}),
            json!({"iss":"https://other.invalid"}),
            json!({"aud":"another"}),
            json!({"role":"service_role"}),
            json!({"aal":"other"}),
            json!({"exp":1}),
            json!({"session_id":null}),
        ] {
            assert!(session(change, json!({})).is_none());
        }
        for change in [
            json!({"is_anonymous":true}),
            json!({"role":"anon"}),
            json!({"aud":"another"}),
        ] {
            assert!(session(json!({}), change).is_none());
        }
    }

    #[tokio::test]
    async fn partial_configuration_stops_startup() {
        for i in 0..4 {
            let mut config = [None, None, None, None];
            config[i] = Some("partial".into());
            assert!(connect(config).await.is_err());
        }
    }
}
