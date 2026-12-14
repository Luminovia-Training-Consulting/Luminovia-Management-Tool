//! Fixed statement identities shared by the command worker and grant installer.
//! Every source view already authorizes its own operation and target.
macro_rules! sources {
    ($($kind:ident => $view:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(crate) enum Source { $($kind),+ }
        impl Source {
            pub(crate) const fn lookup(self)-> &'static str {
                match self {$(Self::$kind => concat!("select occupied from private.retained_",$view," where job_id=$1::text::uuid limit 50001")),+}
            }
            #[allow(dead_code)]
            pub(crate) const ALL: &'static [(Self,&'static str)] = &[$((Self::$kind,$view)),+];
        }
    };
}
sources! {
    Academy => "academy_staff_position",
    Allocate => "allocate_jobs",
    Correct => "correct_jobs",
    Dispatch => "dispatch_write_jobs",
    Edit => "lifecycle_offer",
    Match => "market_write_jobs",
    Publish => "market_write_offers",
    Release => "release_write_jobs",
    Replan => "replan_jobs",
    Training => "block_edit_jobs",
}

pub(crate) const ASSIGNMENT: &str = "update private.removal_assignment_capacity set status=$1,capacity=$4 where id=$2::text::uuid and status=$3";
pub(crate) const DEPENDENTS: &str = "update private.removal_dependent_capacity j set status=$1,capacity=x.positions from unnest($2::text[],$3::integer[]) x(id,positions) where j.id=x.id::uuid";

pub(crate) const COMMISSION: &str = "update private.commission_job set amount=0,total_amount=0,terms_version=$2,capacity=1 where id=$1::text::uuid and terms_version=$3";
pub(crate) const PRICE: &str = "update private.price_job set terms_version=$3,capacity=1 where id=$1::text::uuid and terms_version=$2";
pub(crate) const DEFAULTS: &str = "update private.price_unclaimed_jobs j set terms_version=x.revision,capacity=1 from unnest($1::text[],$2::integer[]) x(id,revision) where j.id=x.id::uuid";
