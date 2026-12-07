# Train Atlas infrastructure (AWS CDK)

- `npm test` runs the CDK assertion tests.
- `npm run synth:offline` synthesizes without AWS credentials (dummy account and a pre-seeded hosted-zone lookup).
- `npm run synth` / `npm run deploy` do a real synth or deploy.

## Rust Lambda bundling

The Rust Lambdas (`crates/mcp`, later `crates/refresh`) are built with `RustFunction` from `cargo-lambda-cdk`, which compiles them at synth time and needs `cargo-lambda` and `zig` installed.

To synthesize without compiling Rust, pass `-c skipBundling=true`. `-c offline=true` implies it, and the tests set it in `test/context.ts`. With bundling skipped, each function uses the placeholder asset in `placeholder-lambda/` (a `bootstrap` that exits with an error). All other function settings stay the same, so do not deploy a template built that way.
