import * as cdk from "aws-cdk-lib";
import * as acm from "aws-cdk-lib/aws-certificatemanager";
import * as iam from "aws-cdk-lib/aws-iam";
import * as lambda from "aws-cdk-lib/aws-lambda";
import * as route53 from "aws-cdk-lib/aws-route53";
import * as s3 from "aws-cdk-lib/aws-s3";
import { Construct } from "constructs";
import { SiteDns } from "./dns";
import { rustLambda } from "./rust-lambda";
import { PRICES_KEY, SiteBuckets } from "./storage";

export interface SiteStackProps extends cdk.StackProps {
  /** Apex domain. Defaults to the `domainName` context value, then "anirab.com". */
  readonly domainName?: string;
}

/**
 * World Train Atlas stack: S3 + CloudFront + ACM + Route 53, MCP Lambda
 * Function URL, and the scheduled Refresh Lambda. Must be deployed to
 * us-east-1 because CloudFront only accepts ACM certificates from there.
 */
export class SiteStack extends cdk.Stack {
  public readonly domainName: string;
  public readonly zone: route53.IHostedZone;
  public readonly certificate: acm.ICertificate;
  /** Private site-assets bucket, read by CloudFront through OAC (Req 13.1). */
  public readonly siteBucket: s3.Bucket;
  /** Private, versioned bucket holding `history/YYYY-MM-DD.json` snapshots. */
  public readonly dataBucket: s3.Bucket;
  /** Bucket construct; exposes `grantDistributionRead` for the distribution. */
  public readonly buckets: SiteBuckets;
  /** MCP server Lambda (Req 13.12). */
  public readonly mcpFunction: lambda.Function;
  /** Function URL used as the CloudFront `/mcp*` origin. */
  public readonly mcpFunctionUrl: lambda.FunctionUrl;

  constructor(scope: Construct, id: string, props?: SiteStackProps) {
    super(scope, id, props);

    this.domainName =
      props?.domainName ?? this.node.tryGetContext("domainName") ?? "anirab.com";

    // --- DNS + certificate (task 14.1, Req 13.3) ---------------------------
    const dns = new SiteDns(this, "Dns", { domainName: this.domainName });
    this.zone = dns.zone;
    this.certificate = dns.certificate;

    // --- Buckets: site (private, OAC) + data (price history) (task 14.2) ---
    this.buckets = new SiteBuckets(this, "Buckets");
    this.siteBucket = this.buckets.siteBucket;
    this.dataBucket = this.buckets.dataBucket;

    // --- MCP Lambda + Function URL (task 14.2, Req 13.12) -----------------
    // Real synth compiles crates/mcp with cargo-lambda; `-c offline=true` or
    // `-c skipBundling=true` substitutes a placeholder asset (see rust-lambda.ts).
    this.mcpFunction = rustLambda(this, "McpFunction", {
      crateDir: "crates/mcp",
      binaryName: "mcp",
      description: "World Train Atlas MCP server (Streamable HTTP at /mcp)",
      memorySize: 256,
      timeout: cdk.Duration.seconds(15),
      environment: {
        SITE_BUCKET: this.siteBucket.bucketName,
        PRICES_KEY,
      },
    });
    // Read access to the published price dataset object only.
    this.mcpFunction.addToRolePolicy(
      new iam.PolicyStatement({
        actions: ["s3:GetObject"],
        resources: [this.siteBucket.arnForObjects(PRICES_KEY)],
      }),
    );
    // CloudFront is the front door; the Function URL itself is unauthenticated.
    this.mcpFunctionUrl = this.mcpFunction.addFunctionUrl({
      authType: lambda.FunctionUrlAuthType.NONE,
    });

    // --- CloudFront distribution, behaviors, headers (task 14.3) ----------
    // TODO(14.3): after creating the distribution, call
    //   this.buckets.grantDistributionRead(distribution);
    // so the site bucket policy allows s3:GetObject + s3:ListBucket for it
    // (missing keys return 404, not 403; Req 13.11).

    // --- CloudFront Function: www redirect + index rewrite (task 14.4) ----

    // --- Route 53 alias records (task 14.6) -------------------------------

    // --- Site asset deployment (task 14.7) --------------------------------

    // --- Refresh Lambda, schedule, SNS, secrets (task 14.8) ---------------
  }
}
