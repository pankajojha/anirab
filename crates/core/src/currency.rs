//! Bundled ISO 4217 currency codes used to validate Price_Records (Req 9.4).
//!
//! The table holds the alphabetic codes from ISO 4217 List One that a fare
//! can be quoted in: national and regional currencies, including a few still
//! in transition (`ANG`/`XCG`, `SLL`/`SLE`, `ZWL`/`ZWG`). It deliberately
//! excludes codes that are not money a ticket is sold in: fund codes (`BOV`,
//! `CHE`, `CHW`, `CLF`, `COU`, `MXV`, `USN`, `UYI`, `UYW`), precious metals
//! (`XAU`, `XAG`, `XPD`, `XPT`), bond-market and SDR units (`XBA`–`XBD`,
//! `XDR`, `XSU`, `XUA`), and the testing / no-currency codes (`XTS`, `XXX`).
//! Withdrawn codes such as `CUC` are not included.

/// Sorted ascending so lookups can binary-search.
pub const ISO_4217_CODES: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "ANG", "AOA", "ARS", "AUD", "AWG", "AZN",
    "BAM", "BBD", "BDT", "BGN", "BHD", "BIF", "BMD", "BND", "BOB", "BRL",
    "BSD", "BTN", "BWP", "BYN", "BZD", "CAD", "CDF", "CHF", "CLP", "CNY",
    "COP", "CRC", "CUP", "CVE", "CZK", "DJF", "DKK", "DOP", "DZD", "EGP",
    "ERN", "ETB", "EUR", "FJD", "FKP", "GBP", "GEL", "GHS", "GIP", "GMD",
    "GNF", "GTQ", "GYD", "HKD", "HNL", "HTG", "HUF", "IDR", "ILS", "INR",
    "IQD", "IRR", "ISK", "JMD", "JOD", "JPY", "KES", "KGS", "KHR", "KMF",
    "KPW", "KRW", "KWD", "KYD", "KZT", "LAK", "LBP", "LKR", "LRD", "LSL",
    "LYD", "MAD", "MDL", "MGA", "MKD", "MMK", "MNT", "MOP", "MRU", "MUR",
    "MVR", "MWK", "MXN", "MYR", "MZN", "NAD", "NGN", "NIO", "NOK", "NPR",
    "NZD", "OMR", "PAB", "PEN", "PGK", "PHP", "PKR", "PLN", "PYG", "QAR",
    "RON", "RSD", "RUB", "RWF", "SAR", "SBD", "SCR", "SDG", "SEK", "SGD",
    "SHP", "SLE", "SLL", "SOS", "SRD", "SSP", "STN", "SVC", "SYP", "SZL",
    "THB", "TJS", "TMT", "TND", "TOP", "TRY", "TTD", "TWD", "TZS", "UAH",
    "UGX", "USD", "UYU", "UZS", "VED", "VES", "VND", "VUV", "WST", "XAF",
    "XCD", "XCG", "XOF", "XPF", "YER", "ZAR", "ZMW", "ZWG", "ZWL",
];

/// True iff `code` is exactly one of [`ISO_4217_CODES`]. Matching is
/// case-sensitive: `"eur"` is rejected.
pub fn is_valid_currency(code: &str) -> bool {
    ISO_4217_CODES.binary_search(&code).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_unique_and_well_formed() {
        assert!(ISO_4217_CODES.windows(2).all(|w| w[0] < w[1]));
        assert!(ISO_4217_CODES
            .iter()
            .all(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase())));
    }

    #[test]
    fn accepts_real_codes() {
        for c in ["EUR", "JPY", "USD", "GBP", "CHF", "INR", "KRW", "CNY", "AED", "ZWL"] {
            assert!(is_valid_currency(c), "{c}");
        }
    }

    #[test]
    fn rejects_malformed_unknown_and_non_fare_codes() {
        for c in ["", "eur", "EU", "EURO", "XYZ", "XXX", "XTS", "XAU", "CUC", " EUR"] {
            assert!(!is_valid_currency(c), "{c:?}");
        }
    }
}
