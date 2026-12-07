# Requirements Document

## Introduction

World Train Atlas is a responsive website hosted at anirab.com that catalogs passenger train services by country. For each train it shows type, top speed, features, service classes, price, and availability, and links to the operator's official website for reservations and reviews. The catalog also lists trains that are in development, with their construction start date and planned or actual completion date. Visitors can browse countries on a world map, open a country section with the country highlighted, and view train routes drawn on a map.

Prices and availability are refreshed once every 24 hours by a scheduled job that reads from pluggable data providers. The first release ships with a curated provider built on published fare ranges. Licensed partner APIs can be added later as additional providers without changing the website. The refresh job flags deals so the website can highlight them.

The website is a static Rust frontend built with Dioxus and the rust-ui component registry, compiled to WebAssembly and pre-rendered to static HTML through Dioxus static site generation. It is served through Amazon CloudFront from a private Amazon S3 bucket. The same catalog and logic are exposed to the GPT platform through a Model Context Protocol (MCP) server written in Rust, running on an AWS Lambda Function URL that sits behind the same CloudFront distribution at the path `/mcp`. The MCP tools return A2UI declarative JSON so that MCP Apps hosts such as ChatGPT render native cards from an embedded A2UI renderer bundle. Infrastructure is defined in AWS CDK (TypeScript) and DNS is in an existing Route 53 hosted zone for anirab.com.

## Glossary

- **Train_Atlas**: The public website served at anirab.com, including all pages and client-side behavior.
- **Catalog**: The versioned dataset of countries, operators, trains, routes, and development projects that the Train_Atlas renders.
- **Train**: A named passenger rail service or rolling-stock line in operation (for example, Shinkansen N700S, Eurostar, Vande Bharat Express).
- **Development_Project**: A train or rail line that is announced, under construction, or in testing and is not yet in passenger service.
- **Train_Type**: One of the categories high-speed, intercity, regional, sleeper/overnight, luxury/tourist, maglev, commuter, or heritage.
- **Service_Class**: A bookable class of travel on a Train, such as economy, first, business, or sleeper berth.
- **Route**: An ordered list of stations with coordinates served by a Train.
- **Operator**: The company or authority that runs a Train and owns its official website.
- **Price_Record**: A fare observation for one Route and Service_Class, holding a currency, minimum price, optional maximum price, availability status, source provider, and retrieval timestamp.
- **Availability_Status**: One of available, limited, sold_out, or unknown.
- **Provider**: A pluggable data source that implements the provider interface and returns Price_Records.
- **Curated_Provider**: The Provider shipped in the first release that returns Price_Records from a maintained dataset of published fare ranges.
- **Refresh_Job**: The scheduled backend process that calls every enabled Provider, validates results, detects deals, and publishes the price dataset.
- **Price_History**: The stored series of past Price_Records per Route and Service_Class, retained for at least 90 days.
- **Deal**: A Price_Record whose minimum price is at least the Deal_Threshold below the median minimum price in the Price_History for the same Route and Service_Class over the previous 30 days, or that the Provider explicitly marks as a promotion.
- **Deal_Threshold**: A configurable percentage, defaulting to 15%.
- **Deal_Detector**: The component of the Refresh_Job that decides whether a Price_Record is a Deal.
- **Stale_Price**: A Price_Record whose retrieval timestamp is more than 48 hours older than the current time.
- **World_Map**: The interactive map on the home page that shows every country that has at least one Train or Development_Project.
- **Country_Page**: The page for one country, listing its Trains and Development_Projects and showing the country highlighted on a map.
- **Route_Map**: The map component that draws a Route as a line with station markers.
- **Deployment_Stack**: The AWS CDK application that provisions the S3 bucket, CloudFront distribution, ACM certificate, Route 53 records, MCP_Server, and Refresh_Job resources.
- **Core_Crate**: The Rust library crate holding the shared domain types and pure logic (catalog validation, pricing, deals, search, filters, sorting, geometry) used by both the Train_Atlas frontend and the MCP_Server.
- **MCP_Server**: The Rust Model Context Protocol server, running on an AWS Lambda Function URL behind CloudFront at `/mcp`, that exposes Catalog and price data to MCP clients such as the GPT platform.
- **MCP_Tool**: A callable operation on the MCP_Server, such as searching trains, fetching a country, listing deals, or listing Development_Projects.
- **A2UI_Payload**: A declarative A2UI JSON document (media type `application/a2ui+json`) returned by an MCP_Tool that names components from the A2UI_Catalog and the data to fill them.
- **A2UI_Catalog**: The fixed set of UI components the Train_Atlas registers for A2UI rendering, such as train card, country summary, deal badge, and route list.
- **A2UI_Renderer**: The self-contained static HTML bundle, served as a `ui://` resource with media type `text/html;profile=mcp-app`, that an MCP Apps host loads in its sandboxed iframe to render A2UI_Payloads natively.

## Requirements

### Requirement 1: Browse trains by country

**User Story:** As a traveler, I want to browse trains grouped by country, so that I can find rail options for the place I plan to visit.

#### Acceptance Criteria

1. THE Train_Atlas SHALL provide a country index listing every country in the Catalog that has at least one Train or Development_Project.
2. THE Train_Atlas SHALL show, for each country in the country index, the country name, flag, count of Trains, and count of Development_Projects.
3. WHEN a visitor selects a country in the country index, THE Train_Atlas SHALL navigate to the Country_Page for that country.
4. THE Country_Page SHALL list every Train in the Catalog whose Operator runs service in that country.
5. THE Country_Page SHALL list every Development_Project in the Catalog located in that country in a section separate from operating Trains.
6. THE Train_Atlas SHALL give each Country_Page a stable URL of the form `/country/{iso-alpha-2-code}`.

### Requirement 2: Train details

**User Story:** As a traveler, I want full details of each train, so that I can compare comfort, speed, and features.

#### Acceptance Criteria

1. THE Train_Atlas SHALL provide a detail page for each Train at a stable URL of the form `/train/{train-slug}`.
2. THE Train_Atlas SHALL show on the Train detail page the Train name, Operator, Train_Type, countries served, top operating speed in km/h and mph, and year of introduction.
3. THE Train_Atlas SHALL show on the Train detail page the list of onboard features, such as Wi-Fi, power outlets, dining car, sleeper berths, accessibility support, and luggage capacity.
4. THE Train_Atlas SHALL show on the Train detail page each Service_Class with its description and included amenities.
5. THE Train_Atlas SHALL show on the Train detail page a quality summary consisting of a comfort rating from 1 to 5 and its source.
6. THE Train_Atlas SHALL show on the Train detail page every Route served by the Train with origin, destination, and typical journey duration.
7. IF a Train attribute is missing in the Catalog, THEN THE Train_Atlas SHALL display "Not available" for that attribute.

### Requirement 3: Price and availability display

**User Story:** As a traveler, I want to see current prices and availability, so that I can plan a budget before booking.

#### Acceptance Criteria

1. THE Train_Atlas SHALL show, for each Route and Service_Class with a Price_Record, the minimum price, the maximum price when present, the currency, and the Availability_Status.
2. THE Train_Atlas SHALL show the retrieval timestamp of each displayed Price_Record.
3. THE Train_Atlas SHALL label every displayed price as indicative and state that the final fare is set on the Operator website.
4. IF a displayed Price_Record is a Stale_Price, THEN THE Train_Atlas SHALL show a "price may be outdated" label next to that price.
5. IF no Price_Record exists for a Route and Service_Class, THEN THE Train_Atlas SHALL display "Price not available" and Availability_Status unknown.
6. THE Train_Atlas SHALL show on each Train card in a list the lowest current minimum price across that Train's Routes and Service_Classes.

### Requirement 4: Trains in development

**User Story:** As a rail enthusiast, I want to see trains and lines being developed, so that I know what is coming and when.

#### Acceptance Criteria

1. THE Train_Atlas SHALL show for each Development_Project the name, country, Operator or sponsoring authority, planned Train_Type, planned top speed, and planned Route endpoints.
2. THE Train_Atlas SHALL show for each Development_Project a status of announced, under_construction, testing, or delayed.
3. THE Train_Atlas SHALL show for each Development_Project the construction start date and the planned completion date.
4. WHEN a Development_Project's planned completion date has been revised in the Catalog, THE Train_Atlas SHALL show the original planned completion date alongside the revised date.
5. THE Train_Atlas SHALL provide a page at `/in-development` listing all Development_Projects sorted by planned completion date, earliest first.
6. IF a Development_Project date is unknown, THEN THE Train_Atlas SHALL display "TBA" for that date.
7. WHEN a Development_Project enters passenger service, THE Catalog SHALL record it as a Train with a link back to the former Development_Project entry.

### Requirement 5: Links to operator websites

**User Story:** As a traveler, I want a link to the official train website, so that I can make a reservation and read reviews.

#### Acceptance Criteria

1. THE Train_Atlas SHALL show on each Train detail page a link to the Operator's official booking page.
2. THE Train_Atlas SHALL show on each Development_Project entry a link to its official project page when one exists in the Catalog.
3. THE Train_Atlas SHALL open external links in a new browser tab with `rel="noopener noreferrer"`.
4. THE Train_Atlas SHALL use only `https` URLs for external links.
5. IF a Train has no official booking URL in the Catalog, THEN THE Train_Atlas SHALL show the Operator's home page link labeled "Operator website".

### Requirement 6: World map and country highlighting

**User Story:** As a visitor, I want a world map that highlights countries, so that I can explore trains geographically.

#### Acceptance Criteria

1. THE Train_Atlas SHALL show the World_Map on the home page with every country that has at least one Train or Development_Project visually highlighted.
2. WHEN a visitor hovers over or focuses a highlighted country on the World_Map, THE Train_Atlas SHALL show a tooltip with the country name and the count of Trains and Development_Projects.
3. WHEN a visitor selects a highlighted country on the World_Map, THE Train_Atlas SHALL navigate to that country's Country_Page.
4. THE Country_Page SHALL show a map with the selected country highlighted and surrounding countries de-emphasized.
5. THE Train_Atlas SHALL allow keyboard users to move between highlighted countries on the World_Map and select one with the Enter key.

### Requirement 7: Route maps

**User Story:** As a traveler, I want to see a train's route on a map, so that I understand where it goes and which stations it stops at.

#### Acceptance Criteria

1. THE Route_Map SHALL draw each Route as a line connecting its stations in order.
2. THE Route_Map SHALL show a marker for each station on the Route with the station name.
3. THE Country_Page SHALL show a Route_Map with all Routes of the country's Trains, each Route drawn in a distinct color with a legend.
4. WHEN a visitor selects a Route in the legend, THE Route_Map SHALL emphasize that Route and de-emphasize the others.
5. WHERE a Route crosses national borders, THE Route_Map SHALL draw the full Route including stations outside the selected country.
6. THE Train_Atlas SHALL provide a text list of stations for each Route as an accessible alternative to the Route_Map.

### Requirement 8: Search and filter

**User Story:** As a traveler, I want to search and filter trains, so that I can quickly find the ones that match my needs.

#### Acceptance Criteria

1. WHEN a visitor enters text in the search box, THE Train_Atlas SHALL show Trains and Development_Projects whose name, Operator, country, or station names contain the text, ignoring case and diacritics.
2. THE Train_Atlas SHALL allow filtering the train list by country, Train_Type, minimum top speed, and Availability_Status.
3. THE Train_Atlas SHALL allow sorting the train list by name, top speed, and lowest current price.
4. WHEN a visitor changes a filter or sort option, THE Train_Atlas SHALL update the URL query string so the filtered view can be shared.
5. IF no Trains match the active search and filters, THEN THE Train_Atlas SHALL show a "No trains match" message with a control to clear all filters.

### Requirement 9: Scheduled price and availability refresh

**User Story:** As the site owner, I want prices and availability refreshed every 24 hours, so that visitors see recent information without manual work.

#### Acceptance Criteria

1. THE Refresh_Job SHALL run once every 24 hours on a schedule.
2. WHEN the Refresh_Job runs, THE Refresh_Job SHALL request Price_Records from every enabled Provider.
3. THE Refresh_Job SHALL accept a Provider only if it implements the provider interface defined in the design.
4. THE Refresh_Job SHALL reject any Price_Record that references an unknown Route or Service_Class, has a negative price, has a maximum price below its minimum price, or has an invalid ISO 4217 currency code.
5. WHEN two Providers return Price_Records for the same Route and Service_Class, THE Refresh_Job SHALL keep the record from the Provider with the higher configured priority.
6. WHEN the Refresh_Job completes, THE Refresh_Job SHALL publish the merged price dataset to the website origin and append the accepted Price_Records to the Price_History.
7. WHEN the Refresh_Job publishes a new price dataset, THE Refresh_Job SHALL invalidate the CloudFront cache for the price dataset path.
8. IF a Provider fails or times out, THEN THE Refresh_Job SHALL keep the previous Price_Records for that Provider's Routes and log the failure.
9. IF every enabled Provider fails in a run, THEN THE Refresh_Job SHALL leave the published price dataset unchanged and send an alert to the configured notification channel.
10. THE Curated_Provider SHALL return Price_Records from a versioned data file in the repository.

### Requirement 10: Deal detection and highlighting

**User Story:** As a budget traveler, I want deals highlighted, so that I can spot good fares quickly.

#### Acceptance Criteria

1. WHEN the Refresh_Job accepts a Price_Record, THE Deal_Detector SHALL mark it as a Deal if its minimum price is at least the Deal_Threshold below the 30-day median minimum price in the Price_History for the same Route and Service_Class.
2. WHEN a Provider marks a Price_Record as a promotion, THE Deal_Detector SHALL mark it as a Deal.
3. IF the Price_History holds fewer than 7 records for a Route and Service_Class in the previous 30 days, THEN THE Deal_Detector SHALL mark the Price_Record as a Deal only if the Provider marks it as a promotion.
4. THE Deal_Detector SHALL record the savings percentage against the 30-day median for every Deal detected by price comparison.
5. THE Train_Atlas SHALL show a "Deal" badge and the savings percentage next to every price that is a Deal.
6. THE Train_Atlas SHALL provide a page at `/deals` listing all current Deals sorted by savings percentage, highest first.
7. IF a Deal is a Stale_Price, THEN THE Train_Atlas SHALL omit it from the `/deals` page.

### Requirement 11: Catalog data management

**User Story:** As the site owner, I want train data kept in a validated, versioned dataset, so that I can add trains and countries safely.

#### Acceptance Criteria

1. THE Catalog SHALL be stored as versioned JSON files in the repository that conform to a published schema.
2. WHEN the site is built, THE build process SHALL validate the Catalog against the schema and fail the build on any violation.
3. IF a Catalog entry references an unknown country code, Operator, Route, or station, THEN THE build process SHALL fail with a message naming the entry and the missing reference.
4. THE Catalog SHALL store station coordinates as WGS84 latitude and longitude.
5. THE Catalog SHALL record a source URL and last-verified date for each Train and Development_Project.

### Requirement 12: Responsive and accessible design

**User Story:** As a visitor on any device, I want the site to work well on phones, tablets, and desktops, so that I can use it anywhere.

#### Acceptance Criteria

1. THE Train_Atlas SHALL render without horizontal scrolling at viewport widths from 320 px to 2560 px.
2. WHILE the viewport width is below 768 px, THE Train_Atlas SHALL show train lists as single-column cards and collapse navigation into a menu button.
3. THE Train_Atlas SHALL meet WCAG 2.2 level AA for color contrast, keyboard operation, and text alternatives.
4. THE Train_Atlas SHALL support touch pan and pinch zoom on the World_Map and Route_Map.
5. THE Train_Atlas SHALL reach a Lighthouse performance score of at least 85 on the home page under mobile emulation.
6. THE Train_Atlas SHALL convey Deal and Availability_Status with text in addition to color.

### Requirement 13: Deployment to CloudFront on anirab.com

**User Story:** As the site owner, I want the site deployed through CloudFront on anirab.com, so that it is fast, secure, and reachable on my domain.

#### Acceptance Criteria

1. THE Deployment_Stack SHALL provision a private S3 bucket for site assets that is readable only by the CloudFront distribution through Origin Access Control.
2. THE Deployment_Stack SHALL provision a CloudFront distribution that serves the Train_Atlas at `anirab.com` and `www.anirab.com`.
3. THE Deployment_Stack SHALL provision an ACM certificate in us-east-1 for `anirab.com` and `www.anirab.com`, validated through DNS in the existing Route 53 hosted zone.
4. THE Deployment_Stack SHALL create Route 53 alias A and AAAA records for `anirab.com` and `www.anirab.com` pointing to the CloudFront distribution.
5. WHEN a request arrives at `www.anirab.com`, THE CloudFront distribution SHALL redirect it to `https://anirab.com` with the same path and query string.
6. WHEN a request arrives over HTTP, THE CloudFront distribution SHALL redirect it to HTTPS.
7. THE CloudFront distribution SHALL add security headers including Strict-Transport-Security, Content-Security-Policy, X-Content-Type-Options, and Referrer-Policy.
8. THE Deployment_Stack SHALL provision the Refresh_Job with an EventBridge schedule, a Lambda function, and IAM permissions limited to writing the price dataset path, reading and writing the Price_History, and creating invalidations on the distribution.
9. THE Deployment_Stack SHALL store Provider credentials in AWS Secrets Manager and never in source code or logs.
10. WHEN a deploy uploads new site assets, THE deploy process SHALL invalidate the CloudFront cache for changed HTML paths.
11. IF a request path matches no asset, THEN THE CloudFront distribution SHALL return the site's 404 page with HTTP status 404.
12. THE Deployment_Stack SHALL provision the MCP_Server as an AWS Lambda function with a Function URL and route the CloudFront path pattern `/mcp*` to that Function URL as an origin.
13. THE CloudFront distribution SHALL disable response caching and forward the `Authorization`, `Content-Type`, `Accept`, and `Mcp-Session-Id` headers for the `/mcp*` path pattern.

### Requirement 14: MCP server for the GPT platform

**User Story:** As a GPT platform user, I want to query the train atlas from ChatGPT, so that I can explore trains, prices, and deals in conversation.

#### Acceptance Criteria

1. THE MCP_Server SHALL serve the Model Context Protocol over Streamable HTTP at `https://anirab.com/mcp`.
2. THE MCP_Server SHALL expose an MCP_Tool to search Trains and Development_Projects by text, country, Train_Type, minimum top speed, and Availability_Status.
3. THE MCP_Server SHALL expose an MCP_Tool to return the Trains and Development_Projects for a given country code.
4. THE MCP_Server SHALL expose an MCP_Tool to return the details of a Train by slug, including its Routes, Service_Classes, and current prices.
5. THE MCP_Server SHALL expose an MCP_Tool to list current Deals sorted by savings percentage, highest first.
6. THE MCP_Server SHALL expose an MCP_Tool to list Development_Projects sorted by planned completion date, earliest first.
7. THE MCP_Server SHALL read the Catalog and the published price dataset from the same sources the Train_Atlas uses and SHALL apply the same search, filter, sort, pricing, and deal logic from the Core_Crate.
8. IF the price dataset cannot be read, THEN THE MCP_Server SHALL return Catalog results with Availability_Status unknown and no prices rather than failing the call.
9. IF an MCP_Tool receives an unknown country code or train slug, THEN THE MCP_Server SHALL return a tool error naming the missing reference.
10. THE MCP_Server SHALL register the A2UI_Renderer as a `ui://` resource with media type `text/html;profile=mcp-app` and SHALL reference it from each MCP_Tool that returns renderable results.

### Requirement 15: A2UI rendering of MCP results

**User Story:** As a GPT platform user, I want results shown as native cards instead of raw text, so that train information is easy to read and act on.

#### Acceptance Criteria

1. WHEN an MCP_Tool returns Trains, Development_Projects, or Deals, THE MCP_Server SHALL return an A2UI_Payload with media type `application/a2ui+json` that references only components in the A2UI_Catalog.
2. THE A2UI_Payload SHALL carry data only and SHALL NOT carry executable code or raw HTML.
3. THE A2UI_Renderer SHALL render each A2UI_Payload using the A2UI_Catalog components and SHALL display the indicative-price note and the operator link for each Train.
4. WHEN a user activates a train card action in the A2UI_Renderer, THE A2UI_Renderer SHALL call the corresponding MCP_Tool through the MCP Apps tools/call channel and render the returned A2UI_Payload.
5. IF an A2UI_Payload references a component not in the A2UI_Catalog, THEN THE A2UI_Renderer SHALL skip that component and render the remaining components.
6. THE A2UI_Renderer SHALL convey Deal and Availability_Status with text in addition to color.
