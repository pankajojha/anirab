import * as cdk from "aws-cdk-lib";
import * as acm from "aws-cdk-lib/aws-certificatemanager";
import * as cloudfront from "aws-cdk-lib/aws-cloudfront";
import * as iam from "aws-cdk-lib/aws-iam";
import * as lambda from "aws-cdk-lib/aws-lambda";
import * as route53 from "aws-cdk-lib/aws-route53";
import * as targets from "aws-cdk-lib/aws-route53-targets";
import * as s3 from "aws-cdk-lib/aws-s3";
import * as sns from "aws-cdk-lib/aws-sns";
import { Construct } from "constructs";
import { RefreshJob } from "./refresh";
import { SiteDistribution } from "./distribution";
import { SiteDns } from "./dns";
import { loadEdgeFunctionCode } from "./edge-function-code";
import { rustLambda } from "./rust-lambda";
import { SiteDeployment } from "./site-deployment";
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
  /** CloudFront distribution serving the apex, `www`, and `/mcp*`. */
  public readonly distribution: cloudfront.Distribution;
  /** Distribution construct (also exposes the response headers policy). */
  public readonly cdn: SiteDistribution;
  /** Uploads of crates/site/dist to the site bucket (Req 13.10). */
  public readonly siteDeployment: SiteDeployment;
  /** Refresh_Job construct: function, schedule, alerts, first-run trigger. */
  public readonly refreshJob: RefreshJob;
  /** Daily price refresh Lambda (Req 9.1, 13.8). */
  public readonly refreshFunction: lambda.Function;
  /** SNS topic for refresh failure alerts (Req 9.8, 9.9). */
  public readonly alertTopic: sns.Topic;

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
    // Req 13.2, 13.6, 13.7, 13.11, 13.13. Decisions documented in distribution.ts.
    //
    // --- CloudFront Function: www redirect + index rewrite (task 14.4) ----
    // Hook: create the viewer-request function here (before the
    // distribution) and assign it to `viewerRequestFunction`.
    // SiteDistribution attaches it to the default behavior only, never /mcp*.
    // Req 13.5. The jest-only export block is stripped from the source.
    const viewerRequestFunction: cloudfront.IFunction = new cloudfront.Function(
      this,
      "ViewerRequestFunction",
      {
        runtime: cloudfront.FunctionRuntime.JS_2_0,
        comment: "www -> apex redirect and index.html rewrite",
        code: cloudfront.FunctionCode.fromInline(loadEdgeFunctionCode()),
      },
    );

    this.cdn = new SiteDistribution(this, "Cdn", {
      domainName: this.domainName,
      certificate: this.certificate,
      siteBucket: this.siteBucket,
      mcpFunctionUrl: this.mcpFunctionUrl,
      viewerRequestFunction,
    });
    this.distribution = this.cdn.distribution;
    // The OAC origin grants s3:GetObject; this adds s3:ListBucket so missing
    // keys return 404, not 403 (Req 13.11).
    this.buckets.grantDistributionRead(this.distribution);

    // --- Route 53 alias records (task 14.6) -------------------------------
    // A + AAAA aliases for the apex and www, both to the distribution
    // (Req 13.4). Pre-existing records with these names must be removed
    // before the first deploy; see infra/README.md. `deleteExisting` is
    // deliberately not set.
    const aliasTarget = route53.RecordTarget.fromAlias(
      new targets.CloudFrontTarget(this.distribution),
    );
    const aliasNames: Array<[string, string]> = [
      ["Apex", dns.domainName],
      ["Www", dns.wwwDomainName],
    ];
    for (const [idPrefix, recordName] of aliasNames) {
      new route53.ARecord(this, `${idPrefix}AliasA`, {
        zone: this.zone,
        recordName,
        target: aliasTarget,
      });
      new route53.AaaaRecord(this, `${idPrefix}AliasAaaa`, {
        zone: this.zone,
        recordName,
        target: aliasTarget,
      });
    }

    // --- Site asset deployment (task 14.7) --------------------------------
    // Two BucketDeployments split crates/site/dist by Cache-Control: hashed
    // bundles immutable for a year, everything else short-cached, pruned,
    // and invalidated (`/*`). `data/*` (prices.json) is never touched.
    // Tests/offline synth upload infra/placeholder-site. Req 13.10; details
    // in site-deployment.ts. 14.8's first-run trigger should run after
    // `this.siteDeployment.pages`.
    this.siteDeployment = new SiteDeployment(this, "SiteDeployment", {
      siteBucket: this.siteBucket,
      distribution: this.distribution,
    });

    // --- Refresh Lambda, schedule, SNS, secrets (task 14.8) ---------------
    // Req 9.1, 13.8, 13.9. Scoped IAM, 24 h schedule, alert topic (email
    // from `-c alertEmail=...`), and a first-run trigger after the pages
    // deployment. Details in refresh.ts.
    this.refreshJob = new RefreshJob(this, "Refresh", {
      siteBucket: this.siteBucket,
      dataBucket: this.dataBucket,
      distribution: this.distribution,
      runAfter: [this.siteDeployment.pages],
    });
    this.refreshFunction = this.refreshJob.function;
    this.alertTopic = this.refreshJob.alertTopic;
  }
}
