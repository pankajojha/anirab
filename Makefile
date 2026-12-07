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
	cd infra && npm test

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

build-lambdas:
	cargo lambda build --release --arm64 -p mcp -p refresh

deploy: build
	cd infra && npx cdk deploy --require-approval broadening $(if $(ALERT_EMAIL),-c alertEmail=$(ALERT_EMAIL),)

smoke:
	BASE_URL=$(BASE_URL) ./e2e/smoke.sh

# A2UI renderer bundle (a2ui-renderer/dist/index.html, embedded by crates/mcp).
.PHONY: build-renderer
build-renderer:
	cd a2ui-renderer && npm install --no-fund --no-audit && npm run build
