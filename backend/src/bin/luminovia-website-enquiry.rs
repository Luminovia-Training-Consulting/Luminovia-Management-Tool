//! Website enquiry Unix HTTP worker entrypoint for `luminovia-website-enquiry`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_workers::run_website_enquiry().await
}
