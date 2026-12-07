import { Annotations, Match, Template } from "aws-cdk-lib/assertions";
import {
  DEPLOYMENT_MEMORY_MB,
  HASHED_ASSET_PATTERNS,
  IMMUTABLE_CACHE_CONTROL,
  PLACEHOLDER_SITE_DIR,
  SHORT_CACHE_CONTROL,
} from "../lib/site-deployment";
import { SiteStack } from "../lib/site-stack";
import { TEST_ZONE_ID, testApp, testEnv } from "./context";

// Basic assertions for task 14.1. The full CDK assertion suite is task 14.9.
describe("SiteStack DNS and certificate", () => {
  const app = testApp();
  const stack = new SiteStack(app, "TestStack", { env: testEnv });
  const template = Template.fromStack(stack);

  test("stack is pinned to us-east-1", () => {
    expect(stack.region).toBe("us-east-1");
  });

  test("hosted zone is looked up for anirab.com", () => {
    expect(stack.zone.hostedZoneId).toBe(TEST_ZONE_ID);
    expect(stack.zone.zoneName).toBe("anirab.com");
  });

  test("certificate covers apex and www with DNS validation in the zone", () => {
    template.resourceCountIs("AWS::CertificateManager::Certificate", 1);
    template.hasResourceProperties("AWS::CertificateManager::Certificate", {
      DomainName: "anirab.com",
      SubjectAlternativeNames: ["www.anirab.com"],
      ValidationMethod: "DNS",
      DomainValidationOptions: Match.arrayWith([
        { DomainName: "anirab.com", HostedZoneId: TEST_ZONE_ID },
        { DomainName: "www.anirab.com", HostedZoneId: TEST_ZONE_ID },
      ]),
    });
  });
});

// Task 14.2: buckets and the MCP Lambda (Req 13.1, 13.12).
describe("SiteStack buckets and MCP Lambda", () => {
  const app = testApp();
  const stack = new SiteStack(app, "TestStack", { env: testEnv });
  const template = Template.fromStack(stack);
  const blockAll = {
    BlockPublicAcls: true,
    BlockPublicPolicy: true,
    IgnorePublicAcls: true,
    RestrictPublicBuckets: true,
  };
  const sse = {
    ServerSideEncryptionConfiguration: [
      { ServerSideEncryptionByDefault: { SSEAlgorithm: "AES256" } },
    ],
  };
  const resolveId = (ref: unknown) => stack.resolve(ref) as { Ref: string };

  test("two buckets, both retained", () => {
    template.resourceCountIs("AWS::S3::Bucket", 2);
    const buckets = template.findResources("AWS::S3::Bucket");
    for (const b of Object.values(buckets)) {
      expect(b.DeletionPolicy).toBe("Retain");
      expect(b.UpdateReplacePolicy).toBe("Retain");
    }
  });

  test("site bucket blocks public access, uses SSE-S3, has no website hosting", () => {
    const id = resolveId(stack.siteBucket.bucketName).Ref;
    const bucket = template.toJSON().Resources[id];
    expect(bucket.Properties.PublicAccessBlockConfiguration).toEqual(blockAll);
    expect(bucket.Properties.BucketEncryption).toEqual(sse);
    expect(bucket.Properties.WebsiteConfiguration).toBeUndefined();
  });

  test("data bucket is private, versioned, and expires history after 400 days", () => {
    const id = resolveId(stack.dataBucket.bucketName).Ref;
    const bucket = template.toJSON().Resources[id];
    expect(bucket.Properties.PublicAccessBlockConfiguration).toEqual(blockAll);
    expect(bucket.Properties.BucketEncryption).toEqual(sse);
    expect(bucket.Properties.VersioningConfiguration).toEqual({ Status: "Enabled" });
    const rules = bucket.Properties.LifecycleConfiguration.Rules;
    const history = rules.find((r: { Prefix?: string }) => r.Prefix === "history/");
    expect(history).toMatchObject({ ExpirationInDays: 400, Status: "Enabled" });
    expect(history.ExpirationInDays).toBeGreaterThanOrEqual(90);
    expect(rules.some((r: { NoncurrentVersionExpiration?: unknown }) => r.NoncurrentVersionExpiration)).toBe(true);
  });

  test("both buckets deny non-TLS requests", () => {
    for (const bucket of [stack.siteBucket, stack.dataBucket]) {
      template.hasResourceProperties("AWS::S3::BucketPolicy", {
        Bucket: stack.resolve(bucket.bucketName),
        PolicyDocument: {
          Statement: Match.arrayWith([
            Match.objectLike({
              Effect: "Deny",
              Condition: { Bool: { "aws:SecureTransport": "false" } },
            }),
          ]),
        },
      });
    }
  });

  test("MCP Lambda is arm64 provided.al2023, 256 MB, 15 s, with bucket env", () => {
    template.hasResourceProperties("AWS::Lambda::Function", {
      Runtime: "provided.al2023",
      Architectures: ["arm64"],
      MemorySize: 256,
      Timeout: 15,
      Environment: {
        Variables: {
          SITE_BUCKET: stack.resolve(stack.siteBucket.bucketName),
          PRICES_KEY: "data/prices.json",
        },
      },
    });
  });

  test("MCP Function URL uses auth type NONE", () => {
    template.resourceCountIs("AWS::Lambda::Url", 1);
    template.hasResourceProperties("AWS::Lambda::Url", {
      AuthType: "NONE",
      TargetFunctionArn: stack.resolve(stack.mcpFunction.functionArn),
    });
  });

  test("MCP Lambda may only s3:GetObject the prices key", () => {
    const roleRef = stack.resolve(stack.mcpFunction.role!.roleName);
    const policies = template.findResources("AWS::IAM::Policy", {
      Properties: { Roles: [roleRef] },
    });
    const statements = Object.values(policies).flatMap(
      (p) => p.Properties.PolicyDocument.Statement,
    );
    const s3Statements = statements.filter((s: { Action: string | string[] }) =>
      [s.Action].flat().some((a) => a.startsWith("s3:")),
    );
    expect(s3Statements).toEqual([
      {
        Effect: "Allow",
        Action: "s3:GetObject",
        Resource: {
          "Fn::Join": [
            "",
            [stack.resolve(stack.siteBucket.bucketArn), "/data/prices.json"],
          ],
        },
      },
    ]);
  });
});

// Task 14.3: distribution, behaviors, headers, error responses
// (Req 13.2, 13.6, 13.7, 13.11, 13.13).
describe("SiteStack CloudFront distribution", () => {
  const app = testApp();
  const stack = new SiteStack(app, "TestStack", { env: testEnv });
  const template = Template.fromStack(stack);
  const dists = template.findResources("AWS::CloudFront::Distribution");
  const config = Object.values(dists)[0]?.Properties.DistributionConfig;

  // Managed policy ids (AWS documented, stable).
  const CACHING_OPTIMIZED = "658327ea-f89d-4fab-a63d-7e88639e58f6";
  const CACHING_DISABLED = "4135ea2d-6df8-44a3-9df3-4b5a84be39ad";
  const ALL_VIEWER_EXCEPT_HOST = "b689b0a8-53d0-40ab-baf2-68738e2966ac";

  const mcpBehavior = () =>
    config.CacheBehaviors.find((b: { PathPattern: string }) => b.PathPattern === "/mcp*");
  const originById = (id: string) =>
    config.Origins.find((o: { Id: string }) => o.Id === id);

  test("one distribution serving apex and www with the certificate", () => {
    template.resourceCountIs("AWS::CloudFront::Distribution", 1);
    expect(config.Aliases).toEqual(["anirab.com", "www.anirab.com"]);
    expect(config.ViewerCertificate).toMatchObject({
      AcmCertificateArn: JSON.parse(
        JSON.stringify(stack.resolve(stack.certificate.certificateArn)),
      ),
      SslSupportMethod: "sni-only",
    });
  });

  test("HTTP/2 and HTTP/3, index.html root, price class ALL", () => {
    expect(config.HttpVersion).toBe("http2and3");
    expect(config.DefaultRootObject).toBe("index.html");
    expect(config.PriceClass).toBe("PriceClass_All");
    expect(config.Enabled).toBe(true);
  });

  test("every behavior redirects HTTP to HTTPS and compresses", () => {
    for (const b of [config.DefaultCacheBehavior, ...config.CacheBehaviors]) {
      expect(b.ViewerProtocolPolicy).toBe("redirect-to-https");
      expect(b.Compress).toBe(true);
    }
  });

  test("404 maps to /404.html with status 404; 403 is not masked", () => {
    expect(config.CustomErrorResponses).toEqual([
      { ErrorCode: 404, ResponseCode: 404, ResponsePagePath: "/404.html", ErrorCachingMinTTL: 60 },
    ]);
  });

  test("default behavior uses the site bucket through OAC with caching optimized", () => {
    const b = config.DefaultCacheBehavior;
    expect(b.CachePolicyId).toBe(CACHING_OPTIMIZED);
    expect(b.AllowedMethods).toEqual(["GET", "HEAD", "OPTIONS"]);
    const origin = originById(b.TargetOriginId);
    expect(origin.DomainName).toEqual(
      stack.resolve(stack.siteBucket.bucketRegionalDomainName),
    );
    expect(origin.OriginAccessControlId).toBeDefined();
    expect(origin.S3OriginConfig).toEqual({ OriginAccessIdentity: "" });
    template.hasResourceProperties("AWS::CloudFront::OriginAccessControl", {
      OriginAccessControlConfig: {
        OriginAccessControlOriginType: "s3",
        SigningBehavior: "always",
        SigningProtocol: "sigv4",
      },
    });
  });

  test("site bucket policy: one GetObject and one ListBucket grant, both scoped to the distribution", () => {
    const policy = Object.values(
      template.findResources("AWS::S3::BucketPolicy", {
        Properties: { Bucket: stack.resolve(stack.siteBucket.bucketName) },
      }),
    )[0];
    const cf = policy.Properties.PolicyDocument.Statement.filter(
      (s: { Principal?: { Service?: string } }) =>
        s.Principal?.Service === "cloudfront.amazonaws.com",
    );
    const actions = cf.flatMap((s: { Action: string | string[] }) => [s.Action].flat());
    expect(actions.sort()).toEqual(["s3:GetObject", "s3:ListBucket"]);
    for (const s of cf) {
      expect(s.Effect).toBe("Allow");
      expect(JSON.stringify(s.Condition.StringEquals["AWS:SourceArn"])).toContain(
        stack.resolve(stack.distribution.distributionId).Ref,
      );
    }
  });

  test("/mcp* routes to the Function URL with caching disabled and all viewer headers except Host", () => {
    const b = mcpBehavior();
    expect(b).toBeDefined();
    expect(b.CachePolicyId).toBe(CACHING_DISABLED);
    expect(b.OriginRequestPolicyId).toBe(ALL_VIEWER_EXCEPT_HOST);
    expect(b.AllowedMethods.sort()).toEqual(
      ["DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT"],
    );
    expect(b.FunctionAssociations ?? []).toEqual([]);
    const origin = originById(b.TargetOriginId);
    expect(origin.CustomOriginConfig).toMatchObject({ OriginProtocolPolicy: "https-only" });
    // Domain is the host part of the Function URL.
    expect(JSON.stringify(origin.DomainName)).toContain(
      stack.resolve(stack.mcpFunctionUrl.url)["Fn::GetAtt"][0],
    );
  });

  test("security headers policy has the required values with override, on every behavior", () => {
    const policies = template.findResources("AWS::CloudFront::ResponseHeadersPolicy");
    expect(Object.keys(policies)).toHaveLength(1);
    const [policyId] = Object.keys(policies);
    const sec = policies[policyId].Properties.ResponseHeadersPolicyConfig.SecurityHeadersConfig;
    expect(sec).toEqual({
      StrictTransportSecurity: {
        AccessControlMaxAgeSec: 63072000,
        IncludeSubdomains: true,
        Preload: true,
        Override: true,
      },
      ContentSecurityPolicy: {
        ContentSecurityPolicy:
          "default-src 'self'; img-src 'self' data:; style-src 'self'; " +
          "script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; " +
          "frame-ancestors 'none'; base-uri 'self'",
        Override: true,
      },
      ContentTypeOptions: { Override: true },
      ReferrerPolicy: { ReferrerPolicy: "strict-origin-when-cross-origin", Override: true },
      FrameOptions: { FrameOption: "DENY", Override: true },
    });
    for (const b of [config.DefaultCacheBehavior, ...config.CacheBehaviors]) {
      expect(b.ResponseHeadersPolicyId).toEqual({ Ref: policyId });
    }
  });
});

// Task 14.6: Route 53 alias records (Req 13.4).
describe("SiteStack Route 53 alias records", () => {
  const app = testApp();
  const stack = new SiteStack(app, "TestStack", { env: testEnv });
  const template = Template.fromStack(stack);
  const distributionId = (
    stack.resolve(stack.distribution.distributionId) as { Ref: string }
  ).Ref;

  test("exactly four record sets: A and AAAA for apex and www", () => {
    const records = Object.values(template.findResources("AWS::Route53::RecordSet"))
      .map((r) => `${r.Properties.Type} ${r.Properties.Name}`)
      .sort();
    expect(records).toEqual([
      "A anirab.com.",
      "A www.anirab.com.",
      "AAAA anirab.com.",
      "AAAA www.anirab.com.",
    ]);
  });

  test.each([
    ["A", "anirab.com."],
    ["AAAA", "anirab.com."],
    ["A", "www.anirab.com."],
    ["AAAA", "www.anirab.com."],
  ])("%s %s aliases the distribution in the looked-up zone", (type, name) => {
    template.hasResourceProperties("AWS::Route53::RecordSet", {
      Type: type,
      Name: name,
      HostedZoneId: TEST_ZONE_ID,
      AliasTarget: {
        DNSName: { "Fn::GetAtt": [distributionId, "DomainName"] },
        HostedZoneId: Match.anyValue(),
      },
    });
  });
});

// Task 14.7: site BucketDeployments (Req 13.10).
describe("SiteStack site deployment", () => {
  const app = testApp();
  const stack = new SiteStack(app, "TestStack", { env: testEnv });
  const template = Template.fromStack(stack);
  const deployments = template.findResources("Custom::CDKBucketDeployment");
  const byCache = (cc: string) =>
    Object.entries(deployments).filter(
      ([, r]) => r.Properties.SystemMetadata?.["cache-control"] === cc,
    );
  const [[hashedId, hashed]] = byCache(IMMUTABLE_CACHE_CONTROL);
  const [[pagesId, pages]] = byCache(SHORT_CACHE_CONTROL);
  const siteBucketRef = (stack.resolve(stack.siteBucket.bucketName) as { Ref: string }).Ref;
  const distributionId = (
    stack.resolve(stack.distribution.distributionId) as { Ref: string }
  ).Ref;

  test("two deployments into the site bucket root, one per Cache-Control", () => {
    expect(Object.keys(deployments)).toHaveLength(2);
    for (const d of [hashed, pages]) {
      expect(d.Properties.DestinationBucketName).toEqual({ Ref: siteBucketRef });
      expect(d.Properties.DestinationBucketKeyPrefix).toBeUndefined();
    }
  });

  test("tests use the placeholder site", () => {
    expect(stack.siteDeployment.sourceDir).toBe(PLACEHOLDER_SITE_DIR);
  });

  test("hashed bundles: immutable one-year cache, only hashed files, never pruned", () => {
    expect(IMMUTABLE_CACHE_CONTROL).toBe("public, max-age=31536000, immutable");
    expect(hashed.Properties.Exclude).toEqual(
      expect.arrayContaining(["*", "data/prices.json", "data/*"]),
    );
    expect(hashed.Properties.Include).toEqual(HASHED_ASSET_PATTERNS);
    expect(hashed.Properties.Prune).toBe(false);
    expect(hashed.Properties.DistributionPaths).toBeUndefined();
  });

  test("pages: short cache, pruned, invalidates /*, excludes prices.json and hashed files", () => {
    expect(pages.Properties.Prune).toBe(true);
    expect(pages.Properties.Exclude).toEqual(
      expect.arrayContaining(["data/prices.json", "data/*", ...HASHED_ASSET_PATTERNS]),
    );
    expect(pages.Properties.Include).toBeUndefined();
    expect(pages.Properties.DistributionId).toEqual({ Ref: distributionId });
    expect(pages.Properties.DistributionPaths).toEqual(["/*"]);
    expect(pages.DependsOn).toEqual(expect.arrayContaining([hashedId]));
  });

  test("hashed patterns match dx bundles but not unhashed assets", () => {
    // fnmatch-style check mirroring `aws s3 sync` filters.
    const toRegex = (p: string) =>
      new RegExp(
        "^" + p.replace(/[.+^${}()|\\]/g, "\\$&").replace(/\*/g, ".*") + "$",
      );
    const isHashed = (k: string) => HASHED_ASSET_PATTERNS.some((p) => toRegex(p).test(k));
    expect(isHashed("assets/site-db50068ec7468723.js")).toBe(true);
    expect(isHashed("assets/site_bg-7f8d9e78c5986c6d.wasm")).toBe(true);
    for (const k of [
      "assets/boot.js",
      "assets/tailwind.css",
      "assets/js/map.js",
      "assets/geo/countries-50m.json",
      "assets/flags/fr.svg",
      "assets/litert/litert_wasm_internal.wasm",
      "index.html",
      "data/prices.json",
    ]) {
      expect(isHashed(k)).toBe(false);
    }
  });

  test("handler Lambda has 1024 MB", () => {
    template.hasResourceProperties("AWS::Lambda::Function", {
      Handler: "index.handler",
      MemorySize: DEPLOYMENT_MEMORY_MB,
    });
    expect(DEPLOYMENT_MEMORY_MB).toBe(1024);
    expect(pagesId).toBeDefined();
  });
});

// Task 14.8: Refresh Lambda, schedule, IAM, secrets, alerts, first-run trigger
// (Req 9.1, 13.8, 13.9).
describe("SiteStack refresh job", () => {
  const build = (context: Record<string, string> = {}) => {
    const app = testApp();
    for (const [k, v] of Object.entries(context)) app.node.setContext(k, v);
    const stack = new SiteStack(app, "TestStack", { env: testEnv });
    return { stack, template: Template.fromStack(stack) };
  };
  const { stack, template } = build({ alertEmail: "alerts@example.com" });
  const fnId = (stack.resolve(stack.refreshFunction.functionName) as { Ref: string }).Ref;
  const fn = template.toJSON().Resources[fnId];
  const env = fn.Properties.Environment.Variables as Record<string, unknown>;
  const roleRef = stack.resolve(stack.refreshFunction.role!.roleName);
  const statements = () =>
    Object.values(
      template.findResources("AWS::IAM::Policy", { Properties: { Roles: [roleRef] } }),
    ).flatMap((p) => p.Properties.PolicyDocument.Statement);

  test("function: arm64 provided.al2023, 512 MB, 5 min, reserved concurrency 1", () => {
    expect(fn.Properties).toMatchObject({
      Runtime: "provided.al2023",
      Architectures: ["arm64"],
      Handler: "bootstrap",
      MemorySize: 512,
      Timeout: 300,
      ReservedConcurrentExecutions: 1,
    });
  });

  test("env vars reference stack resources and hold no secret-looking values", () => {
    expect(env).toEqual({
      SITE_BUCKET: stack.resolve(stack.siteBucket.bucketName),
      DATA_BUCKET: stack.resolve(stack.dataBucket.bucketName),
      DISTRIBUTION_ID: stack.resolve(stack.distribution.distributionId),
      ALERT_TOPIC_ARN: stack.resolve(stack.alertTopic.topicArn),
      PROVIDERS: '[{"id":"curated","enabled":true,"priority":0}]',
      DEAL_THRESHOLD_PCT: "15",
      RUST_LOG: "info",
    });
    for (const k of Object.keys(env)) {
      expect(k).not.toMatch(/SECRET|TOKEN|PASSWORD|API_KEY|CREDENTIAL/i);
    }
    expect(JSON.stringify(env)).not.toMatch(/secret|token|password|apikey|api_key/i);
  });

  test("PROVIDERS is overridable via context", () => {
    const providers = '[{"id":"curated","enabled":true,"priority":0},{"id":"partner","enabled":false,"priority":10}]';
    const { stack: s2, template: t2 } = build({ providers });
    const id = (s2.resolve(s2.refreshFunction.functionName) as { Ref: string }).Ref;
    expect(t2.toJSON().Resources[id].Properties.Environment.Variables.PROVIDERS).toBe(providers);
  });

  test("schedule runs every 24 hours with no flexible window and small retry policy", () => {
    template.resourceCountIs("AWS::Scheduler::Schedule", 1);
    template.hasResourceProperties("AWS::Scheduler::Schedule", {
      ScheduleExpression: "rate(24 hours)",
      FlexibleTimeWindow: { Mode: "OFF" },
      State: "ENABLED",
      Target: Match.objectLike({
        Arn: stack.resolve(stack.refreshFunction.functionArn),
        RetryPolicy: { MaximumRetryAttempts: 2, MaximumEventAgeInSeconds: 3600 },
      }),
    });
  });

  test("IAM statements are exactly the scoped set", () => {
    const join = (arn: unknown, suffix: string) => ({
      "Fn::Join": ["", [stack.resolve(arn), suffix]],
    });
    const distId = stack.resolve(stack.distribution.distributionId);
    expect(statements()).toEqual([
      {
        Sid: "PriceDatasetReadWrite",
        Effect: "Allow",
        Action: ["s3:GetObject", "s3:PutObject"],
        Resource: join(stack.siteBucket.bucketArn, "/data/prices.json"),
      },
      {
        Sid: "SiteBucketListFor404",
        Effect: "Allow",
        Action: "s3:ListBucket",
        Resource: stack.resolve(stack.siteBucket.bucketArn),
      },
      {
        Sid: "PriceHistoryReadWrite",
        Effect: "Allow",
        Action: ["s3:GetObject", "s3:PutObject"],
        Resource: join(stack.dataBucket.bucketArn, "/history/*"),
      },
      {
        Sid: "DataBucketListFor404",
        Effect: "Allow",
        Action: "s3:ListBucket",
        Resource: stack.resolve(stack.dataBucket.bucketArn),
      },
      {
        Sid: "InvalidatePrices",
        Effect: "Allow",
        Action: "cloudfront:CreateInvalidation",
        Resource: {
          "Fn::Join": [
            "",
            ["arn:", { Ref: "AWS::Partition" }, ":cloudfront::123456789012:distribution/", distId],
          ],
        },
      },
      {
        Sid: "ProviderSecrets",
        Effect: "Allow",
        Action: "secretsmanager:GetSecretValue",
        Resource: {
          "Fn::Join": [
            "",
            [
              "arn:",
              { Ref: "AWS::Partition" },
              ":secretsmanager:us-east-1:123456789012:secret:train-atlas/providers/*",
            ],
          ],
        },
      },
      {
        Sid: "PublishAlerts",
        Effect: "Allow",
        Action: "sns:Publish",
        Resource: stack.resolve(stack.alertTopic.topicArn),
      },
    ]);
  });

  test("role keeps only the basic execution managed policy", () => {
    const roleId = (roleRef as { Ref: string }).Ref;
    const role = template.toJSON().Resources[roleId];
    expect(role.Properties.ManagedPolicyArns).toHaveLength(1);
    expect(JSON.stringify(role.Properties.ManagedPolicyArns)).toContain(
      "service-role/AWSLambdaBasicExecutionRole",
    );
  });

  test("SNS topic has an email subscription from the alertEmail context", () => {
    template.resourceCountIs("AWS::SNS::Topic", 1);
    template.resourceCountIs("AWS::SNS::Subscription", 1);
    template.hasResourceProperties("AWS::SNS::Subscription", {
      Protocol: "email",
      Endpoint: "alerts@example.com",
      TopicArn: stack.resolve(stack.alertTopic.topicArn),
    });
  });

  test("without alertEmail: no subscription and a synth warning", () => {
    const { stack: s2, template: t2 } = build();
    t2.resourceCountIs("AWS::SNS::Subscription", 0);
    const warnings = Annotations.fromStack(s2).findWarning("*", Match.stringLikeRegexp("alertEmail"));
    expect(warnings).toHaveLength(1);
  });

  test("first-run trigger invokes the function after the pages deployment", () => {
    const trigger = Object.values(template.findResources("Custom::Trigger"));
    expect(trigger).toHaveLength(1);
    const [[pagesId]] = Object.entries(
      template.findResources("Custom::CDKBucketDeployment"),
    ).filter(([, r]) => r.Properties.SystemMetadata?.["cache-control"] === SHORT_CACHE_CONTROL);
    expect(trigger[0].DependsOn).toEqual(expect.arrayContaining([pagesId]));
    // The trigger invokes the function's current version.
    const versionId = (trigger[0].Properties.HandlerArn as { Ref: string }).Ref;
    const version = template.toJSON().Resources[versionId];
    expect(version.Type).toBe("AWS::Lambda::Version");
    expect(version.Properties.FunctionName).toEqual({ Ref: fnId });
    expect(trigger[0].Properties.InvocationType).toBe("RequestResponse");
    expect(trigger[0].Properties.Timeout).toBe("300000");
  });
});
