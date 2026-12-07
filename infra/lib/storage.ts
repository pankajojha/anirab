import * as cdk from "aws-cdk-lib";
import * as cloudfront from "aws-cdk-lib/aws-cloudfront";
import * as iam from "aws-cdk-lib/aws-iam";
import * as s3 from "aws-cdk-lib/aws-s3";
import { Construct } from "constructs";

/** Object key of the published price dataset in the site bucket. */
export const PRICES_KEY = "data/prices.json";
/** Key prefix of daily Price_History snapshots in the data bucket. */
export const HISTORY_PREFIX = "history/";
/** History snapshots expire after this many days (Req: retain >= 90 days). */
export const HISTORY_RETENTION_DAYS = 400;

/**
 * Private S3 buckets for the site assets and the price history.
 *
 * The site bucket is never public and has no website hosting; CloudFront
 * reads it through Origin Access Control (Req 13.1). Call
 * {@link grantDistributionRead} once the distribution exists so the bucket
 * policy also allows `s3:ListBucket` (the OAC origin grants `s3:GetObject`), which makes missing keys return 404
 * instead of 403 (Req 13.11).
 */
export class SiteBuckets extends Construct {
  public readonly siteBucket: s3.Bucket;
  public readonly dataBucket: s3.Bucket;

  constructor(scope: Construct, id: string) {
    super(scope, id);

    this.siteBucket = new s3.Bucket(this, "SiteBucket", {
      blockPublicAccess: s3.BlockPublicAccess.BLOCK_ALL,
      encryption: s3.BucketEncryption.S3_MANAGED,
      enforceSSL: true,
      objectOwnership: s3.ObjectOwnership.BUCKET_OWNER_ENFORCED,
      removalPolicy: cdk.RemovalPolicy.RETAIN,
    });

    this.dataBucket = new s3.Bucket(this, "DataBucket", {
      blockPublicAccess: s3.BlockPublicAccess.BLOCK_ALL,
      encryption: s3.BucketEncryption.S3_MANAGED,
      enforceSSL: true,
      versioned: true,
      objectOwnership: s3.ObjectOwnership.BUCKET_OWNER_ENFORCED,
      removalPolicy: cdk.RemovalPolicy.RETAIN,
      lifecycleRules: [
        {
          id: "ExpirePriceHistory",
          prefix: HISTORY_PREFIX,
          expiration: cdk.Duration.days(HISTORY_RETENTION_DAYS),
          noncurrentVersionExpiration: cdk.Duration.days(30),
        },
        {
          id: "ExpireNoncurrentVersions",
          noncurrentVersionExpiration: cdk.Duration.days(30),
          abortIncompleteMultipartUploadAfter: cdk.Duration.days(7),
        },
      ],
    });
  }

  /**
   * Lets the given CloudFront distribution list the site bucket.
   * `S3BucketOrigin.withOriginAccessControl` already adds the `s3:GetObject`
   * statement on `bucket/*`; this adds only `s3:ListBucket` on the bucket ARN
   * (no duplicate GetObject grant), which turns missing-key 403s into 404s.
   * Scoped to the one distribution via `AWS:SourceArn`.
   */
  public grantDistributionRead(distribution: cloudfront.IDistribution): void {
    const stack = cdk.Stack.of(this);
    this.siteBucket.addToResourcePolicy(
      new iam.PolicyStatement({
        sid: "AllowCloudFrontList",
        principals: [new iam.ServicePrincipal("cloudfront.amazonaws.com")],
        actions: ["s3:ListBucket"],
        resources: [this.siteBucket.bucketArn],
        conditions: {
          StringEquals: {
            "AWS:SourceArn": stack.formatArn({
              service: "cloudfront",
              region: "",
              resource: "distribution",
              resourceName: distribution.distributionId,
            }),
          },
        },
      }),
    );
  }
}
