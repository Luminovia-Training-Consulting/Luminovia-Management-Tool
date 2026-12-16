//! Fixed statement identities shared by the command worker and grant installer.
//! Every source view already authorizes its own operation and target.
macro_rules! sources {
    ($($kind:ident => $view:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(crate) enum Source { $($kind),+ }
        impl Source {
            pub(crate) fn retained_query(self, job: &str) -> sea_query::SelectStatement {
                use sea_query::{Expr, ExprTrait, Query};
                let table = match self {$(Self::$kind => concat!("retained_", $view)),+};
                Query::select()
                    .column("occupied")
                    .from(("private", table))
                    .and_where(Expr::col("job_id").eq(Expr::val(job.to_owned()).cast_as("text").cast_as("uuid")))
                    .limit(50_001)
                    .take()
            }
            // Exact prior wire signature for upgrading the reader view.
            #[allow(dead_code)]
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
