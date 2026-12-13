-- Optional SQLx reader provisioning. Run as the trusted schema owner.
-- Expose only the historical receipt fields already available to this viewer.
begin;
create view private.invoice_payment_recorders with (security_barrier = true) as
select r.id as payment_id, p.display_name
from public.payment_records r
join public.profiles p on p.id = r.recorded_by
where private.can_read_invoice(r.invoice_id);
revoke all on private.invoice_payment_recorders from public, anon, authenticated, service_role;
grant select on private.invoice_payment_recorders to authenticated;
commit;
