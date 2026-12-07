// Feature: world-train-atlas, Property 8: Only HTTPS external URLs validate
//
// **Validates: Requirements 5.4**
//
// For any generated URL string, the `HttpsUrl` parser accepts it iff it parses
// as a URL whose scheme is `https`.

use atlas_core::schema::HttpsUrl;
use proptest::prelude::*;

/// Independent oracle for the property: "parses as a URL whose scheme is https".
fn oracle(s: &str) -> bool {
    url::Url::parse(s).map(|u| u.scheme() == "https").unwrap_or(false)
}

fn scheme() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => Just("https".to_owned()),
        1 => Just("HTTPS".to_owned()),
        1 => Just("HtTpS".to_owned()),
        2 => Just("http".to_owned()),
        1 => Just("ftp".to_owned()),
        1 => Just("javascript".to_owned()),
        1 => Just("data".to_owned()),
        1 => Just("mailto".to_owned()),
        1 => Just("file".to_owned()),
        1 => Just("httpss".to_owned()),
        1 => "[a-z][a-z0-9+.-]{0,8}",
    ]
}

fn host() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[a-z][a-z0-9-]{0,10}(\\.[a-z]{2,6}){1,2}",
        1 => Just("localhost".to_owned()),
        1 => Just("127.0.0.1".to_owned()),
        1 => Just("[::1]".to_owned()),
    ]
}

fn path_and_query() -> impl Strategy<Value = String> {
    (
        "(/[a-zA-Z0-9._~-]{0,8}){0,3}",
        proptest::option::of("[a-z]{1,5}=[a-z0-9]{0,5}"),
        proptest::option::of("[a-z0-9]{0,5}"),
    )
        .prop_map(|(p, q, f)| {
            let mut s = p;
            if let Some(q) = q {
                s.push('?');
                s.push_str(&q);
            }
            if let Some(f) = f {
                s.push('#');
                s.push_str(&f);
            }
            s
        })
}

/// Well-formed `scheme://host[:port]/path?query#frag` URLs.
fn well_formed() -> impl Strategy<Value = (String, String)> {
    (scheme(), host(), proptest::option::of(1u16..=65535), path_and_query()).prop_map(
        |(sc, h, port, pq)| {
            let port = port.map(|p| format!(":{p}")).unwrap_or_default();
            (sc.clone(), format!("{sc}://{h}{port}{pq}"))
        },
    )
}

/// Malformed or scheme-less inputs that must never validate.
fn malformed() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        // No scheme at all.
        (host(), path_and_query()).prop_map(|(h, pq)| format!("{h}{pq}")),
        // Protocol-relative.
        (host(), path_and_query()).prop_map(|(h, pq)| format!("//{h}{pq}")),
        // https with no host. (Note: "https:///path" is NOT malformed under
        // WHATWG URL rules; it normalizes to "https://path/".)
        Just("https://".to_owned()),
        // Leading junk before the scheme.
        (host(), path_and_query()).prop_map(|(h, pq)| format!("1https://{h}{pq}")),
        // Invalid port.
        host().prop_map(|h| format!("https://{h}:99999/")),
    ]
}

/// Arbitrary strings, biased to sometimes start with an `https:` prefix.
fn arbitrary() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        any::<String>().prop_map(|s| format!("https:{s}")),
        any::<String>().prop_map(|s| format!("https://{s}")),
        "[ -~]{0,40}",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 8
    #[test]
    fn well_formed_urls_validate_iff_scheme_is_https((sc, s) in well_formed()) {
        let expected = sc.eq_ignore_ascii_case("https");
        prop_assert_eq!(HttpsUrl::parse(&s).is_ok(), expected, "input: {}", s);
        prop_assert_eq!(oracle(&s), expected, "oracle disagrees on: {}", s);
    }

    // Feature: world-train-atlas, Property 8
    #[test]
    fn malformed_urls_never_validate(s in malformed()) {
        prop_assert!(HttpsUrl::parse(&s).is_err(), "accepted malformed input: {}", s);
    }

    // Feature: world-train-atlas, Property 8
    #[test]
    fn arbitrary_strings_validate_iff_oracle(s in arbitrary()) {
        let parsed = HttpsUrl::parse(&s);
        prop_assert_eq!(parsed.is_ok(), oracle(&s), "input: {:?}", s);
        if let Ok(u) = parsed {
            // The accepted value preserves the original text.
            prop_assert_eq!(u.to_string(), s);
        }
    }
}
