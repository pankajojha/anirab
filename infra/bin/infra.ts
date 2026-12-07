#!/usr/bin/env node
import * as cdk from "aws-cdk-lib";
import { SiteStack } from "../lib/site-stack";

const REGION = "us-east-1";
// Dummy values for credential-free synth (`npm run synth:offline`). Not a real account.
const OFFLINE_ACCOUNT = "123456789012";
const OFFLINE_ZONE_ID = "Z0000000000OFFLINE";

const app = new cdk.App();
const offline = app.node.tryGetContext("offline") === "true" || app.node.tryGetContext("offline") === true;
const domainName: string = app.node.tryGetContext("domainName") ?? "anirab.com";
const account = offline ? OFFLINE_ACCOUNT : process.env.CDK_DEFAULT_ACCOUNT;

if (offline) {
  // Pre-seed the HostedZone.fromLookup cache so synth needs no AWS calls.
  app.node.setContext(
    `hosted-zone:account=${OFFLINE_ACCOUNT}:domainName=${domainName}:region=${REGION}`,
    { Id: `/hostedzone/${OFFLINE_ZONE_ID}`, Name: `${domainName}.` },
  );
}

// CloudFront requires its ACM certificate in us-east-1, so the whole stack lives there.
new SiteStack(app, "TrainAtlasSite", {
  domainName,
  env: { account, region: REGION },
});
