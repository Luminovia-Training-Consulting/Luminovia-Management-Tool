//! Optional, explicit Unix socket wiring. No owner URL, service key or
//! fallback to another credential source on a partial configuration.
use luminovia_backend::invoice_repository::InvoiceRepository;
use std::ffi::OsString;

pub(super) enum Query {
    Portal(luminovia_backend::invoice_repository::PortalRequest),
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
    Summary { inputs: bool },
    Commission(luminovia_backend::invoice_repository::CommissionRequest),
    Earnings(luminovia_backend::invoice_repository::EarningsRequest),
    Timeline(luminovia_backend::invoice_repository::PaymentRequest),
    Records(Box<luminovia_backend::invoice_repository::RecordRequest>),
}

pub(super) async fn connect(
    config: [Option<OsString>; 4],
    connections: u32,
) -> Result<InvoiceRepository, &'static str> {
    let options = crate::storage::options(config, "Invalid invoice database configuration")?;
    InvoiceRepository::connect(options, connections)
        .await
        .map_err(|_| "Could not initialize invoice database reader")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn partial_configuration_stops_startup() {
        for i in 0..4 {
            let mut config = [None, None, None, None];
            config[i] = Some("partial".into());
            assert!(connect(config, 8).await.is_err());
        }
    }
}
