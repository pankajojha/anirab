# Train Atlas infrastructure (AWS CDK)

- `npm test` runs the CDK assertion tests.
- `npm run synth:offline` synthesizes without AWS credentials (dummy account and a pre-seeded hosted-zone lookup).
- `npm run synth` / `npm run deploy` do a real synth or deploy.

## Rust Lambda bundling

The Rust Lambdas (`crates/mcp`, later `crates/refresh`) are built with `RustFunction` from `cargo-lambda-cdk`, which compiles them at synth time and needs `cargo-lambda` and `zig` installed.

To synthesize without compiling Rust, pass `-c skipBundling=true`. `-c offline=true` implies it, and the tests set it in `test/context.ts`. With bundling skipped, each function uses the placeholder asset in `placeholder-lambda/` (a `bootstrap` that exits with an error). All other function settings stay the same, so do not deploy a template built that way.

## DNS records (before the first deploy)

The stack creates Route 53 alias records (A and AAAA) for `anirab.com` and `www.anirab.com`, pointing at the CloudFront distribution. CloudFormation cannot create a record set that already exists, so the first deploy fails if the hosted zone already has an A, AAAA, or CNAME record for either name.

Before the first deploy, check the zone and remove any such records by hand:

```sh
aws route53 list-resource-record-sets --hosted-zone-id <ZONE_ID> \
  --query "ResourceRecordSets[?Name=='anirab.com.' || Name=='www.anirab.com.']"
```

Leave the NS and SOA records at the apex alone, and keep any MX or TXT records you still need. Removing the old records takes the site offline until the deploy finishes.

`ARecord`/`AaaaRecord` also support `deleteExisting: true`, which adds a custom resource that deletes a matching record before creating the new one. The stack does not enable it: it silently deletes live DNS records with no backup, and it only matches records of the same type, so an existing CNAME still blocks the deploy. Enable it only after deciding that on purpose.
