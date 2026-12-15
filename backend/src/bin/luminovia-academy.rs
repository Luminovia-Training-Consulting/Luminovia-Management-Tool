//! Offline operator only. No listener, HTTP parameters, DSN or credential
//! arguments. A single signed command and its receipt travel over private pipes.
mod academy_export;
mod academy_operator;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if let [mode] = args.as_slice() {
        if mode == "--verify-licence" {
            match academy_operator::offline() {
                Ok(receipt) => println!("{receipt}"),
                Err(_) => {
                    eprintln!("academy_licence_rejected");
                    std::process::exit(1)
                }
            }
            return;
        }
        if academy_export::dispatch(mode).is_err() {
            eprintln!("academy_export_rejected");
            std::process::exit(1)
        }
        return;
    }
    match academy_operator::run().await {
        Ok(receipt) => println!("{receipt}"),
        Err(_) => {
            eprintln!("academy_installation_database_rejected");
            std::process::exit(1)
        }
    }
}
