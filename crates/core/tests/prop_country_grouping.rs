//! Property 2: Country grouping is exact.
mod common;
use atlas_core::catalog::group_by_country;
use atlas_core::schema::IsoAlpha2;
use common::strategies::*;
use proptest::prelude::*;
use proptest::sample::Index;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    // Feature: world-train-atlas, Property 2
    /// **Validates: Requirements 1.4, 1.5**
    #[test]
    fn country_grouping_is_exact(
        catalog in arb_catalog(),
        pick in any::<Index>(),
        use_catalog_code in any::<bool>(),
        random_code in "[A-Z]{2}",
    ) {
        // Codes present in the catalog (countries list) or arbitrary ones,
        // which may or may not be present.
        let countries = catalog.countries();
        let code_str = if use_catalog_code && !countries.is_empty() {
            countries[pick.index(countries.len())].code.as_str().to_owned()
        } else {
            random_code
        };
        let code = IsoAlpha2::parse(&code_str).unwrap();

        let (trains, projects) = group_by_country(&catalog, &code);

        // Reference model: filter in catalog order, compared by id.
        let expected_trains: Vec<&str> = catalog
            .trains()
            .iter()
            .filter(|t| t.served_countries.iter().any(|c| c.as_str() == code_str))
            .map(|t| t.id.as_str())
            .collect();
        let expected_projects: Vec<&str> = catalog
            .development_projects()
            .iter()
            .filter(|p| p.country.as_str() == code_str)
            .map(|p| p.id.as_str())
            .collect();

        let got_trains: Vec<&str> = trains.iter().map(|t| t.id.as_str()).collect();
        let got_projects: Vec<&str> = projects.iter().map(|p| p.id.as_str()).collect();
        prop_assert_eq!(&got_trains, &expected_trains);
        prop_assert_eq!(&got_projects, &expected_projects);

        // No cross-contamination: every returned entry belongs to the code.
        for t in &trains {
            prop_assert!(t.served_countries.iter().any(|c| c.as_str() == code_str),
                "train {} does not serve {}", t.id, code_str);
        }
        for p in &projects {
            prop_assert_eq!(p.country.as_str(), code_str.as_str());
        }
    }
}
