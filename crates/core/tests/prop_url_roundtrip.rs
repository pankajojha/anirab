// Feature: world-train-atlas, Property 14: Filter state round-trips through the URL
//
// For any FilterState (including duplicate/unsorted list values and query
// text that needs URL escaping), decoding the encoded query yields the
// canonical form of the state: `q: Some("")` dropped, list fields sorted and
// deduplicated, scalars unchanged. Encoding is idempotent on canonical
// states, and decoding arbitrary strings never panics and always yields a
// canonical state.
//
// **Validates: Requirements 8.4**

mod common;

use atlas_core::urls::{filter_state_to_query, normalize_filter_state, query_to_filter_state};
use common::strategies::*;
use proptest::prelude::*;

fn is_sorted_unique<T: Ord>(v: &[T]) -> bool {
    v.windows(2).all(|w| w[0] < w[1])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn decode_of_encode_is_normalized_state(s in arb_filter_state()) {
        let query = filter_state_to_query(&s);
        let decoded = query_to_filter_state(&query);
        let expected = normalize_filter_state(&s);
        prop_assert_eq!(&decoded, &expected, "query: {}", query);

        // The canonical form itself: lists sorted+unique, empty q dropped,
        // scalars and non-empty q preserved verbatim.
        prop_assert!(is_sorted_unique(&decoded.country));
        prop_assert!(is_sorted_unique(&decoded.r#type));
        prop_assert!(is_sorted_unique(&decoded.availability));
        let expected_q = s.q.clone().filter(|q| !q.is_empty());
        prop_assert_eq!(&decoded.q, &expected_q);
        prop_assert_eq!(decoded.min_speed_kmh, s.min_speed_kmh);
        prop_assert_eq!(decoded.sort, s.sort);
        prop_assert_eq!(decoded.dir, s.dir);

        // A leading '?' is accepted.
        prop_assert_eq!(query_to_filter_state(&format!("?{query}")), expected);
    }

    #[test]
    fn encoding_is_idempotent(s in arb_filter_state()) {
        let once = filter_state_to_query(&s);
        let twice = filter_state_to_query(&query_to_filter_state(&once));
        prop_assert_eq!(&twice, &once);
        // Normalization is idempotent too.
        let n = normalize_filter_state(&s);
        prop_assert_eq!(normalize_filter_state(&n), n);
    }

    #[test]
    fn decoding_arbitrary_strings_never_panics(raw in ".*") {
        let f = query_to_filter_state(&raw);
        prop_assert_eq!(normalize_filter_state(&f), f.clone());
        // Whatever was decoded round-trips as well.
        prop_assert_eq!(query_to_filter_state(&filter_state_to_query(&f)), f);
    }

    #[test]
    fn decoding_query_like_strings_never_panics(
        raw in r"\??((q|country|type|min_speed_kmh|availability|sort|dir|x)=[A-Za-z0-9_,%+&=. -]{0,12}&?){0,6}"
    ) {
        let f = query_to_filter_state(&raw);
        prop_assert_eq!(normalize_filter_state(&f), f);
    }
}
