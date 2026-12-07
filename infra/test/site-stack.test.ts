import { Match, Template } from "aws-cdk-lib/assertions";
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
