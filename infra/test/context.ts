import * as cdk from "aws-cdk-lib";

/** Dummy account used only in tests and offline synth; not a real account. */
export const TEST_ACCOUNT = "123456789012";
export const TEST_REGION = "us-east-1";
export const TEST_ZONE_ID = "Z0000000000TESTZONE";

/** Context key CDK uses to cache `HostedZone.fromLookup` results. */
export function hostedZoneContextKey(
  domainName = "anirab.com",
  account = TEST_ACCOUNT,
  region = TEST_REGION,
): string {
  return `hosted-zone:account=${account}:domainName=${domainName}:region=${region}`;
}

/** Creates an App whose context satisfies the hosted-zone lookup offline. */
export function testApp(domainName = "anirab.com"): cdk.App {
  // Skip cargo-lambda bundling so tests need no Rust toolchain or zig.
  const app = new cdk.App({ context: { skipBundling: "true" } });
  app.node.setContext(hostedZoneContextKey(domainName), {
    Id: `/hostedzone/${TEST_ZONE_ID}`,
    Name: `${domainName}.`,
  });
  return app;
}

export const testEnv = { account: TEST_ACCOUNT, region: TEST_REGION };
