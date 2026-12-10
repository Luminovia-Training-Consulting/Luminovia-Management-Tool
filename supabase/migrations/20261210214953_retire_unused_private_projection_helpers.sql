begin;

-- Qualification checks became advisory and their former two writers no longer
-- take this lock. The old commission wrapper has been replaced by the view.
drop function if exists private.lock_verified_job_topics(uuid, uuid) restrict;
drop function if exists private.commission_report_before_financial_amendments(uuid) restrict;

-- Notification presentation and delivery use the receipt target projection.
-- Academy has already retired username changes. Keep historical alias rows.
drop function if exists private.customer_order_receipt_title(uuid, text, uuid) restrict;
drop function if exists private.academy_save_username(text, integer) restrict;

commit;
