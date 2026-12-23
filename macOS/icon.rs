include!("assets/mark.rs");
fn main() {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    out.write_all(&rgba(1024)).unwrap();
}
