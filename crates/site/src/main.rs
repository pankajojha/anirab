//! WASM client entry point, built with `dx build --platform web`.
//! Mounts interactive islands into the pre-rendered HTML.

#[cfg(target_arch = "wasm32")]
fn main() {
    site::islands::mount_all();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!(
        "This binary is the WASM client. Build the site with `make build-site`, \
         or pre-render pages with `cargo run -p site --features ssr --bin prerender`."
    );
}
