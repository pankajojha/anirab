# World Train Atlas task runner. `just` is not required; use `make <target>`.
.PHONY: setup check test schema build build-site build-lambdas deploy smoke

ALERT_EMAIL ?=
BASE_URL ?= https://anirab.com

setup:
	rustup show active-toolchain
	cargo binstall -y --locked dioxus-cli@0.6.3 cargo-lambda
	cd infra && npm install
	cd e2e && npm install

check:
	cargo check --workspace --all-targets

schema:
	cargo run -q -p core --bin schema-export

test:
	cargo test --workspace
	cargo test -p site --features ssr
	cd infra && npm test
	cd a2ui-renderer && npm test
	cd edge && npm test

build: build-site build-lambdas

# Static site -> crates/site/dist/. Steps: Tailwind CSS, WASM client (dx),
# then the prerender binary writes one HTML file per route and copies assets
# and the client bundle. Catalog validation runs in crates/site/build.rs.
SITE_CLIENT_DIR := target/dx/site/release/web/public

build-site:
	cd crates/site && npm ci --no-fund --no-audit && npm run css
	cd crates/site && npm run map
	cd crates/site && dx build --release --platform web
	cargo run -q --release -p site --features ssr --bin prerender -- --client $(SITE_CLIENT_DIR)

# Same as build-site plus the optional LiteRT.js on-device search ranker on
# /trains (task 8.13; crates/site/LITERT.md). Adds ~22 MB of runtime WASM
# under dist/assets/litert/, fetched only on /trains after a query is typed.
.PHONY: build-site-litert
build-site-litert:
	cd crates/site && npm ci --no-fund --no-audit && npm run css
	cd crates/site && npm run map
	cd crates/site && npm run litert
	cd crates/site && dx build --release --platform web --features litert
	cargo run -q --release -p site --features ssr,litert --bin prerender -- --client $(SITE_CLIENT_DIR) --litert crates/site/litert-build

build-lambdas:
	cargo lambda build --release --arm64 -p mcp -p refresh

# Production: Cloudflare (Workers Static Assets + KV + D1 + Cron, free plan).
# Builds the site, compiles crates/edge to Wasm, and runs `cf deploy` in
# edge/. Needs a signed-in `cf` (cf auth whoami). See docs/architecture/cloudflare-architecture.html.
deploy: build-site
	cd edge && npm ci --no-fund --no-audit && npm test && npm run deploy < /dev/null
	BASE_URL=$(BASE_URL) ./e2e/smoke.sh

# Original AWS design (CloudFront + Lambda via CDK); not the live deployment.
# Preflight, test, build the site, then cdk deploy. See scripts/deploy.sh.
.PHONY: deploy-aws
deploy-aws:
	ALERT_EMAIL=$(ALERT_EMAIL) ./scripts/deploy.sh

# Post-deploy checks; env overrides: WWW_URL, MCP_URL, SKIP_*_CHECKS (e2e/smoke.sh).
smoke:
	BASE_URL=$(BASE_URL) ./e2e/smoke.sh

# A2UI renderer bundle (a2ui-renderer/dist/index.html, embedded by crates/mcp).
.PHONY: build-renderer
build-renderer:
	cd a2ui-renderer && npm install --no-fund --no-audit && npm run build
# Build-output tests (task 8.15): builds crates/site/dist/ then checks one page
# per country/train and external-link/CSP hygiene in every dist/**/*.html.
# The tests are #[ignore] so plain `make test` does not need the site toolchain.
.PHONY: test-site-dist
test-site-dist: build-site
	cargo test -p site --test build_output -- --ignored
# Lighthouse CI (task 16.3, Req 12.5): home page, mobile preset, 3 runs,
# performance >= 0.85 (error), a11y/best-practices >= 0.9 (warn). Uses the
# existing crates/site/dist/; run `make build-site` first if it is stale.
# Set CHROME_PATH to use a specific Chrome. Reports: e2e/.lighthouseci/.
.PHONY: lighthouse
lighthouse:
	@test -f crates/site/dist/index.html || $(MAKE) build-site
	cd e2e && npm run lhci

# Playwright end-to-end tests (task 16.1) against crates/site/dist, served by
# e2e/server.mjs (CloudFront emulation + fresh fixture prices). Uses bundled
# browsers when installed (`cd e2e && npx playwright install chromium webkit`),
# otherwise system Google Chrome; WebKit is skipped if absent.
# Set BASE_URL to test a running site instead. Extra args: E2E_ARGS=...
.PHONY: e2e
e2e:
	@test -f crates/site/dist/index.html || $(MAKE) build-site
	cd e2e && npx playwright test $(E2E_ARGS)
