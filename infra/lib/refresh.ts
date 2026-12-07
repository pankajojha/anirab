import * as cdk from "aws-cdk-lib";
import * as cloudfront from "aws-cdk-lib/aws-cloudfront";
import * as iam from "aws-cdk-lib/aws-iam";
import * as lambda from "aws-cdk-lib/aws-lambda";
import * as scheduler from "aws-cdk-lib/aws-scheduler";
import * as schedulerTargets from "aws-cdk-lib/aws-scheduler-targets";
import * as s3 from "aws-cdk-lib/aws-s3";
import * as sns from "aws-cdk-lib/aws-sns";
import * as subs from "aws-cdk-lib/aws-sns-subscriptions";
import * as triggers from "aws-cdk-lib/triggers";
import { Construct } from "constructs";
import { rustLambda } from "./rust-lambda";
import { HISTORY_PREFIX, PRICES_KEY } from "./storage";

/** Secrets Manager name prefix the Refresh Lambda may read (Req 13.9). */
export const PROVIDER_SECRET_PREFIX = "train-atlas/providers/";
/** `PROVIDERS` value used when the `providers` context is not set. */
export const DEFAULT_PROVIDERS = [{ id: "curated", enabled: true, priority: 0 }];
/** Deal threshold passed to the Refresh Lambda (Req 10, default 15%). */
export const DEAL_THRESHOLD_PCT = "15";
export const REFRESH_MEMORY_MB = 512;
export const REFRESH_TIMEOUT = cdk.Duration.minutes(5);

export interface RefreshJobProps {
  readonly siteBucket: s3.IBucket;
  readonly dataBucket: s3.IBucket;
  readonly distribution: cloudfront.IDistribution;
  /** The first-run trigger executes after these constructs (the pages deployment). */
  readonly runAfter: Construct[];
}

/**
 * Reads the `providers` context (JSON string or array) and returns the
 * `PROVIDERS` env value. Throws on malformed JSON so a typo fails synth
 * instead of the first scheduled run.
 */
export function providersEnv(scope: Construct): string {
  const raw = scope.node.tryGetContext("providers");
  if (raw === undefined || raw === null || raw === "") {
    return JSON.stringify(DEFAULT_PROVIDERS);
  }
  const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
  if (!Array.isArray(parsed)) {
    throw new Error("context `providers` must be a JSON array of provider configs");
  }
  return JSON.stringify(parsed);
}

/**
 * Refresh_Job: Rust Lambda run every 24 hours by EventBridge Scheduler, with
 * IAM limited to the price dataset, the price history, one invalidation
 * target, provider secrets, and the alert topic (Req 9.1, 13.8, 13.9).
 */
export class RefreshJob extends Construct {
  public readonly function: lambda.Function;
  public readonly alertTopic: sns.Topic;
  public readonly schedule: scheduler.Schedule;
  public readonly firstRun: triggers.Trigger;

  constructor(scope: Construct, id: string, props: RefreshJobProps) {
    super(scope, id);
    const stack = cdk.Stack.of(this);

    // --- Alerts (Req 9.8, 9.9) --------------------------------------------
    this.alertTopic = new sns.Topic(this, "AlertTopic", {
      displayName: "World Train Atlas refresh alerts",
      enforceSSL: true,
    });
    const alertEmail = this.node.tryGetContext("alertEmail");
    if (typeof alertEmail === "string" && alertEmail.trim() !== "") {
      this.alertTopic.addSubscription(new subs.EmailSubscription(alertEmail.trim()));
    } else {
      cdk.Annotations.of(this).addWarningV2(
        "train-atlas:noAlertEmail",
        "No `alertEmail` context set: refresh alerts publish to SNS with no subscriber. " +
          "Deploy with `-c alertEmail=you@example.com`.",
      );
    }

    // --- Function ----------------------------------------------------------
    // No secrets in env: provider credentials are fetched at run time from
    // Secrets Manager under PROVIDER_SECRET_PREFIX (Req 13.9).
    this.function = rustLambda(this, "Function", {
      crateDir: "crates/refresh",
      binaryName: "refresh",
      description: "World Train Atlas daily price and availability refresh",
      memorySize: REFRESH_MEMORY_MB,
      timeout: REFRESH_TIMEOUT,
      // Runs must never overlap (schedule, retries, first-run trigger).
      reservedConcurrentExecutions: 1,
      environment: {
        SITE_BUCKET: props.siteBucket.bucketName,
        DATA_BUCKET: props.dataBucket.bucketName,
        DISTRIBUTION_ID: props.distribution.distributionId,
        ALERT_TOPIC_ARN: this.alertTopic.topicArn,
        PROVIDERS: providersEnv(this),
        DEAL_THRESHOLD_PCT,
        RUST_LOG: "info",
      },
    });

    // --- IAM: explicit statements only (Req 13.8). The default
    // AWSLambdaBasicExecutionRole managed policy stays for CloudWatch Logs.
    //
    // ListBucket is granted without an `s3:prefix` condition on purpose:
    // the code reads possibly-missing keys with GetObject (no prices.json
    // on first run, gaps in history/), and S3 only returns 404 instead of
    // 403 when the caller has ListBucket. A GetObject request carries no
    // `s3:prefix` key, so a prefix-conditioned ListBucket would not apply
    // and those reads would fail with AccessDenied.
    const statements = [
      new iam.PolicyStatement({
        sid: "PriceDatasetReadWrite",
        actions: ["s3:GetObject", "s3:PutObject"],
        resources: [props.siteBucket.arnForObjects(PRICES_KEY)],
      }),
      new iam.PolicyStatement({
        sid: "SiteBucketListFor404",
        actions: ["s3:ListBucket"],
        resources: [props.siteBucket.bucketArn],
      }),
      new iam.PolicyStatement({
        sid: "PriceHistoryReadWrite",
        actions: ["s3:GetObject", "s3:PutObject"],
        resources: [props.dataBucket.arnForObjects(`${HISTORY_PREFIX}*`)],
      }),
      new iam.PolicyStatement({
        sid: "DataBucketListFor404",
        actions: ["s3:ListBucket"],
        resources: [props.dataBucket.bucketArn],
      }),
      new iam.PolicyStatement({
        sid: "InvalidatePrices",
        actions: ["cloudfront:CreateInvalidation"],
        resources: [props.distribution.distributionArn],
      }),
      new iam.PolicyStatement({
        sid: "ProviderSecrets",
        actions: ["secretsmanager:GetSecretValue"],
        resources: [
          stack.formatArn({
            service: "secretsmanager",
            resource: "secret",
            resourceName: `${PROVIDER_SECRET_PREFIX}*`,
            arnFormat: cdk.ArnFormat.COLON_RESOURCE_NAME,
          }),
        ],
      }),
      new iam.PolicyStatement({
        sid: "PublishAlerts",
        actions: ["sns:Publish"],
        resources: [this.alertTopic.topicArn],
      }),
    ];
    for (const s of statements) this.function.addToRolePolicy(s);

    // --- Schedule: once every 24 hours (Req 9.1) ---------------------------
    // Retries are kept small; a missed day is caught by the next run and
    // the site flags prices older than 48 h.
    this.schedule = new scheduler.Schedule(this, "Schedule", {
      description: "Daily World Train Atlas price refresh",
      // `ScheduleExpression.rate(Duration.hours(24))` normalizes to
      // "rate(1 day)"; the literal keeps the template matching Req 9.1 text.
      // Both are equivalent to Scheduler.
      schedule: scheduler.ScheduleExpression.expression("rate(24 hours)", cdk.TimeZone.ETC_UTC),
      timeWindow: scheduler.TimeWindow.off(),
      target: new schedulerTargets.LambdaInvoke(this.function, {
        retryAttempts: 2,
        maxEventAge: cdk.Duration.hours(1),
      }),
    });

    // --- First-run trigger -------------------------------------------------
    // Invokes the function once after the pages deployment so prices.json
    // exists right after the first deploy. Synchronous (RequestResponse) so
    // the deploy waits for the run; the curated provider needs no network,
    // so a failure here signals a real bug. `executeOnHandlerChange: false`
    // means later code updates don't re-run it: the daily schedule covers
    // those, and every deploy excludes data/* from pruning.
    this.firstRun = new triggers.Trigger(this, "FirstRun", {
      handler: this.function,
      executeAfter: props.runAfter,
      executeOnHandlerChange: false,
      invocationType: triggers.InvocationType.REQUEST_RESPONSE,
      timeout: REFRESH_TIMEOUT,
    });
  }
}
