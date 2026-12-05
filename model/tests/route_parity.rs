//! A page the router renders but the server does not serve answers 404 on direct navigation and
//! refresh, which is the trap of adding a page: it needs a route in `app.rs` and the same path in
//! `leptos_paths`.

use std::fs;
use std::path::Path;

fn read(root: &str, relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(root).join(relative);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("Cant read {}: {error}", path.display()))
}

/// Every `path!("...")` literal of a source file.
fn macro_paths(source: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut rest = source;
    while let Some(found) = rest.find("path!(\"") {
        rest = &rest[found + "path!(\"".len()..];
        let Some(end) = rest.find('"') else {
            break;
        };
        paths.push(rest[..end].to_owned());
        rest = &rest[end..];
    }
    paths
}

/// Every `"..."` literal of a source slice.
fn quoted(source: &str) -> Vec<String> {
    let mut literals = Vec::new();
    let mut rest = source;
    while let Some(found) = rest.find('"') {
        rest = &rest[found + 1..];
        let Some(end) = rest.find('"') else {
            break;
        };
        literals.push(rest[..end].to_owned());
        rest = &rest[end..];
    }
    literals
}

/// The paths inside `let leptos_paths = vec![...]`.
fn server_paths(source: &str) -> Vec<String> {
    let start = source.find("let leptos_paths").expect("server has no leptos_paths list");
    let rest = &source[start..];
    let open = rest.find("[").expect("leptos_paths is not a list");
    let close = rest[open..].find(']').expect("leptos_paths list is not closed");
    quoted(&rest[open..open + close])
}

#[test]
fn every_app_route_is_served() {
    let app = read("../app", "src/app.rs");
    let served = server_paths(&read("../server", "src/app_router/build_app_router.rs"));

    let missing: Vec<String> = macro_paths(&app)
        .into_iter()
        .filter(|path| !path.is_empty() && path != "/" && !served.contains(path))
        .collect();

    assert!(
        missing.is_empty(),
        "Add {} to `leptos_paths` in server/src/app_router/build_app_router.rs, otherwise direct \
         navigation and refresh 404",
        missing.iter().map(|path| format!("\"{path}\"")).collect::<Vec<_>>().join(", ")
    );
}
