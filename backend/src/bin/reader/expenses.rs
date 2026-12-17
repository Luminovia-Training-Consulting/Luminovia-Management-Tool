//! The personal projection never exposes billing customers or reviewer identities.
use super::Projection;

#[path = "expenses/projections.rs"]
mod projections;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("expense_actor", projections::expense_actor()),
    built_view!("expense_selection", projections::expense_selection()),
    built_view!("expense_invoices", projections::expense_invoices()),
    built_view!("expense_assignments", projections::expense_assignments()),
    built_view!("expense_slots", projections::expense_slots()),
];
#[path = "expenses/write.rs"]
mod write;

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Commands;

    #[test]
    fn expense_command_grants_require_actor_and_scanned_unblocked_receipts() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("expense_fixture"))).unwrap();
        let ddl = String::from_utf8(output).unwrap();
        assert_eq!(ddl.matches("/rpc/lecturer_expense_action").count(), 10);
        let receipt = ddl
            .split_once("create or replace view private.expense_write_reservations ")
            .unwrap()
            .1
            .split_once("create or replace view")
            .unwrap()
            .0;
        for check in [
            "owner_id",
            "expected_sha256",
            "scanner_version",
            "'clean'",
            "deletion_operations",
            "deletion_storage_fences",
            "'portal-clean'",
            "'portal-quarantine'",
            "select,update(expense_id)",
        ] {
            assert!(receipt.contains(check), "{check}");
        }
        assert!(ddl.contains("grant select,update(state,revision,approved_amount,review_note,invoice_id,paid_on,payment_reference,updated_at) on private.expense_write_staff"));
        assert!(ddl.contains("grant insert on private.expense_write_audit"));
    }
}
