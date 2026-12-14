-- Only in a disposable, fully migrated PostgreSQL fixture. No permanent records.
-- From backend/ with PGDATABASE pointing at that isolated clone:
-- psql -XqAt -v ON_ERROR_STOP=1 -f ../scripts/testing/fixtures/legacy/platform_split_daily.sql |
--   cargo run --locked --example platform_split_probe
begin;
create temporary table schedules (
  scenario text, zone text, start_at timestamptz, end_at timestamptz
) on commit drop;

insert into schedules values
  ('spring','Europe/Berlin','2027-03-28 01:00+01','2027-03-28 04:00+02'),
  ('fall','Europe/Berlin','2027-10-31 01:00+02','2027-10-31 04:00+01'),
  ('same_day','Europe/Berlin','2027-06-11 08:00+02','2027-06-11 12:00+02'),
  ('same_day','Europe/Berlin','2027-06-11 13:00+02','2027-06-11 16:00+02'),
  ('midnight','America/New_York','2027-03-14 22:00-04','2027-03-15 00:00-04'),
  ('overnight','Asia/Kolkata','2027-05-01 23:00+05:30','2027-05-02 00:00:00.000001+05:30'),
  ('gaps','Europe/Berlin','2027-03-26 20:00+01','2027-03-28 12:00+02'),
  ('gaps','Europe/Berlin','2027-03-28 13:00+02','2027-03-28 14:00+02'),
  ('gaps','Europe/Berlin','2027-04-04 10:00+02','2027-04-04 11:00+02'),
  ('rounding','UTC','2027-06-11 08:00+00','2027-06-11 08:16+00');

create temporary table cases on commit drop as
select gen_random_uuid() id, scenario, zone, rate_unit
from (select distinct scenario,zone from schedules) dates
cross join unnest(array['fixed_total','per_day','per_hour','per_teaching_unit']) rate_unit;

insert into public.jobs(id,title,customer_name,delivery_type,amount,total_amount,currency,rate_unit,terms,time_zone)
select id, scenario,'Synthetic fixture','online',1,1,'EUR',rate_unit,'Fixture only',zone from cases;

insert into public.job_sessions(job_id, starts_at, ends_at)
select id, start_at, end_at from cases join schedules using (scenario,zone);

-- The timezone adapter supplies endpoints and local ordinals, not totals or day counts.
with snapshots as (
  select c.id, c.scenario, c.rate_unit,
    string_agg(concat_ws(' ',
      (extract(epoch from starts_at)*1000000)::bigint,
      (extract(epoch from ends_at)*1000000)::bigint,
      (starts_at at time zone c.zone)::date - date '1970-01-01',
      ((ends_at - interval '1 microsecond') at time zone c.zone)::date - date '1970-01-01'
    ), ' ' order by starts_at) sessions
  from cases c join public.job_sessions s on c.id=s.job_id
  group by c.id,c.scenario,c.rate_unit
), budgets(rate,total,daily) as (
  values (3,8,4),(25,15,1),(1,2,1),(4000,40000,5000),(300,1500,0),(500,4000,4000)
  union all
  select 1 + (n*7919)%1000000, 1 + (n*1523)%5000000, (n*173)%50000
  from generate_series(1,200) n
), results as materialized (
  select snapshots.*, rate,total,daily,
    private.fixed_daily_platform_split(id, (rate/100.0)::numeric(12,2),
      (total/100.0)::numeric(12,2), (daily/100.0)::numeric(12,2)) split
  from snapshots cross join budgets
)
select concat_ws(' ',scenario,rate_unit,rate,total,daily,
  case when split is null then 'invalid' else concat_ws(' ',
    ((split->>'amount')::numeric*100)::bigint,
    ((split->>'total_amount')::numeric*100)::bigint,
    ((split->>'platform_total_amount')::numeric*100)::bigint,
    ((split->>'platform_percent')::numeric*100)::bigint) end,
  sessions)
from results order by scenario,rate_unit,rate,total,daily;
rollback;
