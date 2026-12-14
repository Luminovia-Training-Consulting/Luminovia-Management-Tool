//! Offline operator only. No listener, HTTP parameters, DSN or credential
//! arguments. A single signed command and its receipt travel over private pipes.
mod academy_operator;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    match academy_operator::run().await {
        Ok(receipt) => println!("{receipt}"),
        Err(_) => {
            eprintln!("academy_installation_database_rejected");
            std::process::exit(1)
        }
    }
}
