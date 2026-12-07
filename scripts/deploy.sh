#!/usr/bin/env bash
# Build, test and deploy World Train Atlas (task 16.4). Invoked by `make deploy`.
#
#   ALERT_EMAIL=you@example.com AWS_PROFILE=my-sso-profile make deploy
#
# Steps: preflight -> make test -> renderer bundle (if missing) -> site SSG ->
# build-output tests -> cdk deploy. The MCP and refresh Lambdas are compiled by
# cargo-lambda inside `cdk deploy` (RustFunction in infra/lib/rust-lambda.ts),
# so this script does not run `make build-lambdas` first; that would compile
# both crates twice. The preflight instead checks cargo-lambda and zig exist,
# so a missing toolchain fails in seconds rather than mid-synth.
#
# Environment:
#   ALERT_EMAIL   required; subscribed to the refresh-failure alert topic
#   AWS_PROFILE   optional; passed to aws and cdk as --profile
#   SKIP_TESTS=1  optional; skip `make test` (build-output tests still run)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

die() { echo "deploy: $*" >&2; exit 1; }
step() { printf '\n==> %s\n' "$*"; }

# ---- preflight ----
step "Preflight"
[[ -n "${ALERT_EMAIL:-}" ]] || die "ALERT_EMAIL is not set (e.g. make deploy ALERT_EMAIL=you@example.com)"
[[ "$ALERT_EMAIL" == *@*.* ]] || die "ALERT_EMAIL '$ALERT_EMAIL' does not look like an email address"

for tool in cargo npx aws dx; do
  command -v "$tool" >/dev/null || die "'$tool' not found on PATH (run 'make setup')"
done
command -v cargo-lambda >/dev/null || die "cargo-lambda not found; install with 'cargo binstall cargo-lambda'"
command -v zig >/dev/null || die "zig not found; cargo-lambda needs it to cross-compile for arm64 Lambda (brew install zig)"

PROFILE_ARGS=()
if [[ -n "${AWS_PROFILE:-}" ]]; then
  PROFILE_ARGS=(--profile "$AWS_PROFILE")
fi
if ! identity="$(aws sts get-caller-identity "${PROFILE_ARGS[@]}" --query '[Account,Arn]' --output text 2>&1)"; then
  die "no usable AWS credentials${AWS_PROFILE:+ for profile '$AWS_PROFILE'}: $identity
  Set AWS_PROFILE and run 'aws sso login --profile <name>' first."
fi
account="${identity%%[[:space:]]*}"
echo "AWS identity: $identity"
echo "Hint: the stack deploys to us-east-1; if this account is not CDK-bootstrapped there, run:"
echo "  cd infra && npx cdk bootstrap ${PROFILE_ARGS[*]} aws://$account/us-east-1"

# ---- tests ----
if [[ "${SKIP_TESTS:-0}" == 1 ]]; then
  step "Tests skipped (SKIP_TESTS=1)"
else
  step "make test"
  make test
fi

# ---- build ----
if [[ ! -f a2ui-renderer/dist/index.html ]]; then
  step "make build-renderer (a2ui-renderer/dist missing)"
  make build-renderer
fi

step "make build-site"
make build-site

step "Build-output tests"
cargo test -p site --test build_output -- --ignored

# ---- deploy ----
step "cdk deploy"
cd infra
npx cdk deploy TrainAtlasSite --require-approval broadening "${PROFILE_ARGS[@]}" -c "alertEmail=$ALERT_EMAIL"

echo
echo "deploy: done. Run 'make smoke' to check the live site."
