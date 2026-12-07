/**
 * Requirements-traceability suite for the Deployment_Stack (task 14.9).
 *
 * One `describe` per requirement id, each asserting the key synthesized
 * template facts for that requirement. The per-task suites in
 * `site-stack.test.ts` (14.1–14.8) and `edge-function*.test.ts` (CloudFront
 * Function behavior) go deeper; this file guarantees every requirement in
 * 9.1 and 13.1–13.13 has at least one explicit, named check.
 */
import { Template } from "aws-cdk-lib/assertions";
import { SiteStack } from "../lib/site-stack";
import { TEST_ACCOUNT, TEST_ZONE_ID, testApp, testEnv } from "./context";

// AWS-managed CloudFront policy ids (documented and stable).
const CACHING_OPTIMIZED = "658327ea-f89d-4fab-a63d-7e88639e58f6";
const CACHING_DISABLED = "4135ea2d-6df8-44a3-9df3-4b5a84be39ad";
const ALL_VIEWER_EXCEPT_HOST = "b689b0a8-53d0-40ab-baf2-68738e2966ac";

type Json = any; // eslint-disable-line @typescript-eslint/no-explicit-any
type Statement = {
  Sid?: string;
  Effect: string;
  Action: string | string[];
  Resource: Json;
  Principal?: Json;
  Condition?: Json;
};

const app = testApp();
const stack = new SiteStack(app, "TestStack", { env: testEnv });
const template = Template.fromStack(stack);
const resources: Record<string, Json> = template.toJSON().Resources;

const refOf = (token: unknown): string => (stack.resolve(token) as { Ref: string }).Ref;
const ofType = (type: string): Array<[string, Json]> =>
  Object.entries(resources).filter(([, r]) => r.Type === type);
const actions = (s: Statement): string[] => [s.Action].flat();
const resourcesOf = (s: Statement): Json[] => [s.Resource].flat();

const siteBucketId = refOf(stack.siteBucket.bucketName);
const dataBucketId = refOf(stack.dataBucket.bucketName);
const distributionId = refOf(stack.distribution.distributionId);
const [, distribution] = ofType("AWS::CloudFront::Distribution")[0];
const config = distribution.Properties.DistributionConfig;
const allBehaviors: Json[] = [config.DefaultCacheBehavior, ...config.CacheBehaviors];
const mcpBehavior = config.CacheBehaviors.find((b: Json) => b.PathPattern === "/mcp*");
const originById = (id: string) => config.Origins.find((o: Json) => o.Id === id);

const bucketPolicyStatements = (bucketId: string): Statement[] =>
  ofType("AWS::S3::BucketPolicy")
    .filter(([, p]) => p.Properties.Bucket?.Ref === bucketId)
    .flatMap(([, p]) => p.Properties.PolicyDocument.Statement);

/** All identity-policy statements: AWS::IAM::Policy plus inline role policies. */
const identityStatements = (): Array<{ owner: string; statement: Statement }> => [
  ...ofType("AWS::IAM::Policy").flatMap(([id, p]) =>
    p.Properties.PolicyDocument.Statement.map((statement: Statement) => ({ owner: id, statement })),
  ),
  ...ofType("AWS::IAM::Role").flatMap(([id, r]) =>
    (r.Properties.Policies ?? []).flatMap((p: Json) =>
      p.PolicyDocument.Statement.map((statement: Statement) => ({ owner: id, statement })),
    ),
  ),
];

const refreshRoleRef = stack.resolve(stack.refreshFunction.role!.roleName);
const refreshStatements = (): Statement[] =>
  Object.values(
    template.findResources("AWS::IAM::Policy", { Properties: { Roles: [refreshRoleRef] } }),
  ).flatMap((p) => p.Properties.PolicyDocument.Statement);

describe("Req 13.1 private site bucket via OAC", () => {
  const blockAll = {
    BlockPublicAcls: true,
    BlockPublicPolicy: true,
    IgnorePublicAcls: true,
    RestrictPublicBuckets: true,
  };

  test("both buckets block all public access and have no website hosting", () => {
    const buckets = ofType("AWS::S3::Bucket");
    expect(buckets.map(([id]) => id).sort()).toEqual([dataBucketId, siteBucketId].sort());
    for (const [, b] of buckets) {
      expect(b.Properties.PublicAccessBlockConfiguration).toEqual(blockAll);
      expect(b.Properties.WebsiteConfiguration).toBeUndefined();
      expect(b.Properties.AccessControl).toBeUndefined();
    }
  });

  test("site origin uses an S3 Origin Access Control that signs every request", () => {
    const origin = originById(config.DefaultCacheBehavior.TargetOriginId);
    expect(origin.DomainName).toEqual({ "Fn::GetAtt": [siteBucketId, "RegionalDomainName"] });
    expect(origin.S3OriginConfig).toEqual({ OriginAccessIdentity: "" });
    const oacId = origin.OriginAccessControlId["Fn::GetAtt"][0];
    expect(resources[oacId].Type).toBe("AWS::CloudFront::OriginAccessControl");
    expect(resources[oacId].Properties.OriginAccessControlConfig).toMatchObject({
      OriginAccessControlOriginType: "s3",
      SigningBehavior: "always",
      SigningProtocol: "sigv4",
    });
    template.resourceCountIs("AWS::CloudFront::CloudFrontOriginAccessIdentity", 0);
  });

  test("site bucket policy Allows only CloudFront, conditioned on this distribution", () => {
    const allows = bucketPolicyStatements(siteBucketId).filter((s) => s.Effect === "Allow");
    expect(allows.length).toBeGreaterThan(0);
    for (const s of allows) {
      expect(s.Principal).toEqual({ Service: "cloudfront.amazonaws.com" });
      const sourceArn = JSON.stringify(s.Condition?.StringEquals?.["AWS:SourceArn"]);
      expect(sourceArn).toContain(":distribution/");
      expect(sourceArn).toContain(`{"Ref":"${distributionId}"}`);
    }
    expect(allows.flatMap(actions).sort()).toEqual(["s3:GetObject", "s3:ListBucket"]);
  });

  test("no bucket policy Allows a wildcard principal", () => {
    for (const id of [siteBucketId, dataBucketId]) {
      for (const s of bucketPolicyStatements(id)) {
        if (s.Effect !== "Allow") continue;
        expect(s.Principal).not.toBe("*");
        expect(JSON.stringify(s.Principal)).not.toMatch(/"AWS":"\*"/);
      }
    }
  });

  test("data bucket has no Allow statements (only the TLS-only Deny)", () => {
    const statements = bucketPolicyStatements(dataBucketId);
    expect(statements.filter((s) => s.Effect === "Allow")).toEqual([]);
    expect(statements).toEqual([
      expect.objectContaining({
        Effect: "Deny",
        Condition: { Bool: { "aws:SecureTransport": "false" } },
      }),
    ]);
  });
});

describe("Req 13.2 distribution serves anirab.com and www.anirab.com", () => {
  test("one distribution with both aliases and the stack certificate over SNI", () => {
    template.resourceCountIs("AWS::CloudFront::Distribution", 1);
    expect(config.Aliases).toEqual(["anirab.com", "www.anirab.com"]);
    expect(config.ViewerCertificate).toMatchObject({
      AcmCertificateArn: JSON.parse(JSON.stringify(stack.resolve(stack.certificate.certificateArn))),
      SslSupportMethod: "sni-only",
      MinimumProtocolVersion: "TLSv1.2_2021",
    });
    expect(config.Enabled).toBe(true);
    expect(config.DefaultRootObject).toBe("index.html");
  });
});

describe("Req 13.3 ACM certificate in us-east-1 with DNS validation", () => {
  test("the stack (and therefore the certificate) is in us-east-1", () => {
    expect(stack.region).toBe("us-east-1");
    // Created in-stack, not imported from another region.
    template.resourceCountIs("AWS::CertificateManager::Certificate", 1);
    expect(JSON.stringify(stack.resolve(stack.certificate.certificateArn))).not.toContain(
      "arn:aws:acm:",
    );
  });

  test("apex + www SAN, DNS-validated in the existing hosted zone", () => {
    template.hasResourceProperties("AWS::CertificateManager::Certificate", {
      DomainName: "anirab.com",
      SubjectAlternativeNames: ["www.anirab.com"],
      ValidationMethod: "DNS",
      DomainValidationOptions: [
        { DomainName: "anirab.com", HostedZoneId: TEST_ZONE_ID },
        { DomainName: "www.anirab.com", HostedZoneId: TEST_ZONE_ID },
      ],
    });
    // The zone is looked up, never created.
    template.resourceCountIs("AWS::Route53::HostedZone", 0);
  });
});

describe("Req 13.4 Route 53 alias A and AAAA records", () => {
  test("exactly four alias records to the distribution in the existing zone", () => {
    const records = ofType("AWS::Route53::RecordSet").map(([, r]) => r.Properties);
    expect(records.map((r) => `${r.Type} ${r.Name}`).sort()).toEqual([
      "A anirab.com.",
      "A www.anirab.com.",
      "AAAA anirab.com.",
      "AAAA www.anirab.com.",
    ]);
    for (const r of records) {
      expect(r.HostedZoneId).toBe(TEST_ZONE_ID);
      expect(r.AliasTarget.DNSName).toEqual({ "Fn::GetAtt": [distributionId, "DomainName"] });
      expect(r.ResourceRecords).toBeUndefined();
    }
  });
});

describe("Req 13.5 www redirect function on the default behavior only", () => {
  // Redirect behavior itself is covered by edge-function*.test.ts.
  const [[fnId, fn]] = ofType("AWS::CloudFront::Function");

  test("one CloudFront Function, JS 2.0 runtime, auto-published", () => {
    template.resourceCountIs("AWS::CloudFront::Function", 1);
    expect(fn.Properties.FunctionConfig.Runtime).toBe("cloudfront-js-2.0");
    expect(fn.Properties.AutoPublish).toBe(true);
  });

  test("associated as viewer-request on the default behavior and nowhere else", () => {
    expect(config.DefaultCacheBehavior.FunctionAssociations).toEqual([
      { EventType: "viewer-request", FunctionARN: { "Fn::GetAtt": [fnId, "FunctionARN"] } },
    ]);
    for (const b of config.CacheBehaviors) {
      expect(b.FunctionAssociations ?? []).toEqual([]);
    }
  });
});

describe("Req 13.6 HTTP redirects to HTTPS", () => {
  test("every behavior uses redirect-to-https", () => {
    expect(allBehaviors.length).toBeGreaterThanOrEqual(2);
    for (const b of allBehaviors) {
      expect(b.ViewerProtocolPolicy).toBe("redirect-to-https");
    }
  });
});

describe("Req 13.7 security headers", () => {
  const [[policyId, policy]] = ofType("AWS::CloudFront::ResponseHeadersPolicy");
  const sec = policy.Properties.ResponseHeadersPolicyConfig.SecurityHeadersConfig;

  test("exact header values, each overriding origin headers", () => {
    expect(sec.StrictTransportSecurity).toEqual({
      AccessControlMaxAgeSec: 63072000,
      IncludeSubdomains: true,
      Preload: true,
      Override: true,
    });
    expect(sec.ContentSecurityPolicy).toEqual({
      ContentSecurityPolicy:
        "default-src 'self'; img-src 'self' data:; style-src 'self'; " +
        "script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; " +
        "frame-ancestors 'none'; base-uri 'self'",
      Override: true,
    });
    expect(sec.ContentTypeOptions).toEqual({ Override: true });
    expect(sec.ReferrerPolicy).toEqual({
      ReferrerPolicy: "strict-origin-when-cross-origin",
      Override: true,
    });
  });

  test("the headers policy is attached to every behavior", () => {
    template.resourceCountIs("AWS::CloudFront::ResponseHeadersPolicy", 1);
    for (const b of allBehaviors) {
      expect(b.ResponseHeadersPolicyId).toEqual({ Ref: policyId });
    }
  });
});

describe("Req 9.1 / 13.8 refresh job: daily EventBridge schedule, Lambda, scoped IAM", () => {
  const fnId = refOf(stack.refreshFunction.functionName);

  test("EventBridge Scheduler runs the refresh Lambda every 24 hours", () => {
    template.resourceCountIs("AWS::Scheduler::Schedule", 1);
    const [[, schedule]] = ofType("AWS::Scheduler::Schedule");
    expect(schedule.Properties.ScheduleExpression).toBe("rate(24 hours)");
    expect(schedule.Properties.State).toBe("ENABLED");
    expect(schedule.Properties.Target.Arn).toEqual({ "Fn::GetAtt": [fnId, "Arn"] });
    expect(resources[fnId].Type).toBe("AWS::Lambda::Function");
  });

  test("scheduler role may only invoke the refresh function", () => {
    const roleId = stack.resolve(
      ofType("AWS::Scheduler::Schedule")[0][1].Properties.Target.RoleArn,
    )["Fn::GetAtt"][0];
    const statements = Object.values(
      template.findResources("AWS::IAM::Policy", { Properties: { Roles: [{ Ref: roleId }] } }),
    ).flatMap((p) => p.Properties.PolicyDocument.Statement);
    expect(statements).toEqual([
      {
        Effect: "Allow",
        Action: "lambda:InvokeFunction",
        Resource: [
          { "Fn::GetAtt": [fnId, "Arn"] },
          { "Fn::Join": ["", [{ "Fn::GetAtt": [fnId, "Arn"] }, ":*"]] },
        ],
      },
    ]);
  });

  test("refresh IAM is exactly the implemented action/resource set", () => {
    // `s3:ListBucket` on the site and data bucket ARNs is intentionally
    // unconditioned: S3 returns 404 (not 403) for missing keys only when the
    // caller has ListBucket, and GetObject requests carry no `s3:prefix`
    // key, so a prefix condition would never match. Rationale:
    // infra/lib/refresh.ts, comment above `const statements`.
    const sitePrices = {
      "Fn::Join": ["", [{ "Fn::GetAtt": [siteBucketId, "Arn"] }, "/data/prices.json"]],
    };
    const history = {
      "Fn::Join": ["", [{ "Fn::GetAtt": [dataBucketId, "Arn"] }, "/history/*"]],
    };
    const simplified = refreshStatements().map((s) => ({
      Effect: s.Effect,
      Action: actions(s).sort(),
      Resource: s.Resource,
      Condition: s.Condition,
    }));
    expect(simplified).toEqual([
      { Effect: "Allow", Action: ["s3:GetObject", "s3:PutObject"], Resource: sitePrices },
      { Effect: "Allow", Action: ["s3:ListBucket"], Resource: { "Fn::GetAtt": [siteBucketId, "Arn"] } },
      { Effect: "Allow", Action: ["s3:GetObject", "s3:PutObject"], Resource: history },
      { Effect: "Allow", Action: ["s3:ListBucket"], Resource: { "Fn::GetAtt": [dataBucketId, "Arn"] } },
      {
        Effect: "Allow",
        Action: ["cloudfront:CreateInvalidation"],
        Resource: {
          "Fn::Join": [
            "",
            [
              "arn:",
              { Ref: "AWS::Partition" },
              `:cloudfront::${TEST_ACCOUNT}:distribution/`,
              { Ref: distributionId },
            ],
          ],
        },
      },
      {
        Effect: "Allow",
        Action: ["secretsmanager:GetSecretValue"],
        Resource: {
          "Fn::Join": [
            "",
            [
              "arn:",
              { Ref: "AWS::Partition" },
              `:secretsmanager:us-east-1:${TEST_ACCOUNT}:secret:train-atlas/providers/*`,
            ],
          ],
        },
      },
      { Effect: "Allow", Action: ["sns:Publish"], Resource: stack.resolve(stack.alertTopic.topicArn) },
    ]);
  });

  test("no refresh S3 write outside the price dataset and history prefix", () => {
    for (const s of refreshStatements()) {
      if (!actions(s).some((a) => /^s3:(Put|Delete)/.test(a))) continue;
      expect(JSON.stringify(s.Resource)).toMatch(/\/data\/prices\.json"|\/history\/\*"/);
      expect(actions(s).some((a) => a.startsWith("s3:Delete"))).toBe(false);
    }
  });
});

describe("Req 13.9 provider credentials only in Secrets Manager", () => {
  const SECRET_NAME = /secret|token|password|passwd|credential|api[_-]?key|private[_-]?key|access[_-]?key|_KEY$/i;
  const SECRET_VALUE = /secret|token|password|passwd|credential|api[_-]?key|private[_-]?key|access[_-]?key|key=/i;
  /** Non-secret env var names that legitimately match the name pattern. */
  const ALLOWED_NAMES = new Set(["PRICES_KEY"]);

  test("no Lambda environment variable looks like a secret", () => {
    const lambdas = ofType("AWS::Lambda::Function");
    expect(lambdas.length).toBeGreaterThan(0);
    const offenders: string[] = [];
    for (const [id, fn] of lambdas) {
      const vars: Record<string, unknown> = fn.Properties.Environment?.Variables ?? {};
      for (const [name, value] of Object.entries(vars)) {
        // Values are literals or CFN refs; neither may carry secret material.
        const badName = !ALLOWED_NAMES.has(name) && SECRET_NAME.test(name);
        if (badName || SECRET_VALUE.test(JSON.stringify(value))) {
          offenders.push(`${id}.${name}`);
        }
      }
    }
    expect(offenders).toEqual([]);
  });

  test("Secrets Manager access is granted only via the train-atlas/providers/* ARN", () => {
    const grants = identityStatements().filter(({ statement }) =>
      actions(statement).some((a) => a.toLowerCase().startsWith("secretsmanager:") || a === "*"),
    );
    expect(grants).toHaveLength(1);
    const [{ owner, statement }] = grants;
    expect(resources[owner].Properties.Roles).toEqual([refreshRoleRef]);
    expect(actions(statement)).toEqual(["secretsmanager:GetSecretValue"]);
    expect(resourcesOf(statement)).toHaveLength(1);
    expect(JSON.stringify(statement.Resource)).toMatch(/:secret:train-atlas\/providers\/\*"\]\]\}$/);
  });

  test("no secret material is defined in the template", () => {
    for (const [, s] of ofType("AWS::SecretsManager::Secret")) {
      expect(s.Properties.SecretString).toBeUndefined();
    }
  });
});

describe("Req 13.10 deploy invalidates changed HTML paths", () => {
  const deployments = ofType("Custom::CDKBucketDeployment").map(([, d]) => d.Properties);

  test("the pruned HTML deployment invalidates /* on this distribution", () => {
    const invalidating = deployments.filter((d) => d.DistributionPaths);
    expect(invalidating).toHaveLength(1);
    const [pages] = invalidating;
    expect(pages.DestinationBucketName).toEqual({ Ref: siteBucketId });
    expect(pages.Prune).toBe(true);
    expect(pages.DistributionId).toEqual({ Ref: distributionId });
    expect(pages.DistributionPaths).toEqual(["/*"]);
  });

  test("no deployment touches the refresh-owned price dataset", () => {
    for (const d of deployments) {
      expect(d.Exclude).toEqual(expect.arrayContaining(["data/prices.json"]));
    }
  });
});

describe("Req 13.11 unmatched paths return /404.html with status 404", () => {
  test("only 404 is mapped, to /404.html with response code 404", () => {
    expect(config.CustomErrorResponses).toEqual([
      expect.objectContaining({ ErrorCode: 404, ResponseCode: 404, ResponsePagePath: "/404.html" }),
    ]);
  });

  test("CloudFront may ListBucket so S3 answers missing keys with 404, not 403", () => {
    const list = bucketPolicyStatements(siteBucketId).find((s) =>
      actions(s).includes("s3:ListBucket"),
    );
    expect(list).toMatchObject({
      Effect: "Allow",
      Principal: { Service: "cloudfront.amazonaws.com" },
      Resource: { "Fn::GetAtt": [siteBucketId, "Arn"] },
    });
  });
});

describe("Req 13.12 MCP Lambda Function URL behind /mcp*", () => {
  const mcpFnId = refOf(stack.mcpFunction.functionName);
  const [[urlId, url]] = ofType("AWS::Lambda::Url");

  test("one Function URL on the MCP Lambda with auth type NONE", () => {
    template.resourceCountIs("AWS::Lambda::Url", 1);
    expect(url.Properties).toMatchObject({
      AuthType: "NONE",
      TargetFunctionArn: { "Fn::GetAtt": [mcpFnId, "Arn"] },
    });
  });

  test("/mcp* behavior origin is the Function URL host over HTTPS", () => {
    expect(mcpBehavior).toBeDefined();
    const origin = originById(mcpBehavior.TargetOriginId);
    expect(origin.DomainName).toEqual({
      "Fn::Select": [2, { "Fn::Split": ["/", { "Fn::GetAtt": [urlId, "FunctionUrl"] }] }],
    });
    expect(origin.CustomOriginConfig).toMatchObject({
      OriginProtocolPolicy: "https-only",
      OriginSSLProtocols: ["TLSv1.2"],
    });
    expect(origin.S3OriginConfig).toBeUndefined();
  });

  test("the default behavior stays on the S3 origin", () => {
    expect(config.DefaultCacheBehavior.TargetOriginId).not.toBe(mcpBehavior.TargetOriginId);
    expect(config.DefaultCacheBehavior.CachePolicyId).toBe(CACHING_OPTIMIZED);
  });
});

describe("Req 13.13 /mcp* disables caching and forwards MCP headers", () => {
  test("CachingDisabled cache policy", () => {
    expect(mcpBehavior.CachePolicyId).toBe(CACHING_DISABLED);
  });

  test("AllViewerExceptHostHeader origin request policy (forwards Authorization, Content-Type, Accept, Mcp-Session-Id)", () => {
    // The managed policy forwards all viewer headers except Host; the
    // Authorization caveat for GET/HEAD is documented in distribution.ts.
    expect(mcpBehavior.OriginRequestPolicyId).toBe(ALL_VIEWER_EXCEPT_HOST);
    template.resourceCountIs("AWS::CloudFront::OriginRequestPolicy", 0);
  });

  test("ALLOW_ALL methods so POST/DELETE reach the MCP server", () => {
    expect([...mcpBehavior.AllowedMethods].sort()).toEqual([
      "DELETE",
      "GET",
      "HEAD",
      "OPTIONS",
      "PATCH",
      "POST",
      "PUT",
    ]);
  });
});

describe("Stack-wide IAM sanity: no wildcard actions or resources", () => {
  /**
   * Allowlisted wildcard uses, by owning resource logical-id prefix:
   * - `CustomCDKBucketDeployment`: the CDK-managed BucketDeployment handler
   *   role. CDK grants `cloudfront:GetInvalidation` and
   *   `cloudfront:CreateInvalidation` on `Resource: "*"` (not configurable;
   *   GetInvalidation does not support resource-level scoping in CDK's
   *   grant). Needed for Req 13.10 invalidations.
   */
  const WILDCARD_RESOURCE_ALLOWLIST = ["CustomCDKBucketDeployment"];
  const allowlisted = (owner: string) =>
    WILDCARD_RESOURCE_ALLOWLIST.some((prefix) => owner.startsWith(prefix));

  test("no Allow statement has Action \"*\" or a service-wide wildcard", () => {
    for (const { owner, statement } of identityStatements()) {
      for (const a of actions(statement)) {
        expect(`${owner}:${a}`).not.toMatch(/:(\*|[a-z0-9-]+:\*)$/);
      }
    }
  });

  test("Resource \"*\" appears only in allowlisted CDK-managed roles", () => {
    const offenders = identityStatements()
      .filter(({ statement }) => resourcesOf(statement).includes("*"))
      .map(({ owner, statement }) => ({ owner, actions: actions(statement) }));
    expect(offenders.filter(({ owner }) => !allowlisted(owner))).toEqual([]);
    // The allowlisted wildcard is limited to the invalidation actions.
    for (const o of offenders) {
      expect(o.actions.sort()).toEqual([
        "cloudfront:CreateInvalidation",
        "cloudfront:GetInvalidation",
      ]);
    }
  });

  test("the only public Lambda permissions are the MCP Function URL invokes", () => {
    // Function URLs with auth NONE require `Principal: "*"` permissions:
    // lambda:InvokeFunctionUrl (FunctionUrlAuthType NONE) and, per AWS's
    // newer Function URL model, lambda:InvokeFunction restricted to calls
    // made through the URL (InvokedViaFunctionUrl). CloudFront is the front door.
    const mcpArn = { "Fn::GetAtt": [refOf(stack.mcpFunction.functionName), "Arn"] };
    const publicPerms = ofType("AWS::Lambda::Permission")
      .map(([, p]) => p.Properties)
      .filter((p) => p.Principal === "*");
    expect(publicPerms.length).toBeGreaterThanOrEqual(1);
    for (const p of publicPerms) {
      expect(p.FunctionName).toEqual(mcpArn);
      if (p.Action === "lambda:InvokeFunctionUrl") {
        expect(p.FunctionUrlAuthType).toBe("NONE");
      } else {
        expect(p).toMatchObject({ Action: "lambda:InvokeFunction", InvokedViaFunctionUrl: true });
      }
    }
    expect(publicPerms.map((p) => p.Action)).toContain("lambda:InvokeFunctionUrl");
  });
});
