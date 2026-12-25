//! Thin binary entrypoint for `luminovia-reader`.

use std::io;

fn main() -> io::Result<()> {
    luminovia_reader::run()
}
