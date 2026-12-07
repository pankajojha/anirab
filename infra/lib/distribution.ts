import * as cdk from "aws-cdk-lib";
import * as acm from "aws-cdk-lib/aws-certificatemanager";
import * as cloudfront from "aws-cdk-lib/aws-cloudfront";
import * as origins from "aws-cdk-lib/aws-cloudfront-origins";
import * as lambda from "aws-cdk-lib/aws-lambda";
import * as s3 from "aws-cdk-lib/aws-s3";
import { Construct } from "constructs";

/** Path pattern routed to the MCP Lambda Function URL (Req 13.12, 14.1). */
export const MCP_PATH_PATTERN = "/mcp*";

/** Site Content-Security-Policy. `'wasm-unsafe-eval'` is needed by the Dioxus WASM bundle. */
export const CONTENT_SECURITY_POLICY = [
  "default-src 'self'",
  "img-src 'self' data:",
  "style-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "connect-src 'self'",
  "frame-ancestors 'none'",
  "base-uri 'self'",
].join("; ");

/** HSTS lifetime: two years, the minimum accepted by the preload list is one. */
export const HSTS_MAX_AGE = cdk.Duration.seconds(63072000);

export interface SiteDistributionProps {
  /** Apex domain, e.g. `anirab.com`. The distribution also serves `www.{domainName}`. */
  readonly domainName: string;
  /** us-east-1 certificate covering the apex and `www`. */
  readonly certificate: acm.ICertificate;
  /** Private site-assets bucket, read through OAC. */
  readonly siteBucket: s3.IBucket;
  /** MCP Lambda Function URL (auth type NONE; CloudFront is the front door). */
  readonly mcpFunctionUrl: lambda.IFunctionUrl;
  /**
   * Viewer-request CloudFront Function for the default behavior only
   * (www redirect + index rewrite, task 14.4). Never attached to `/mcp*`.
   */
  readonly viewerRequestFunction?: cloudfront.IFunction;
}

/**
 * CloudFront distribution for anirab.com (Req 13.2, 13.6, 13.7, 13.11, 13.13).
 *
 * Decisions:
 * - Price class ALL: the catalog covers trains worldwide (Japan, India,
 *   Europe, ...), so visitors are global. The extra cost over PRICE_CLASS_100
 *   is small at this site's traffic and buys edge latency in Asia, South
 *   America, and Oceania (helps the Lighthouse target, Req 12.5).
 * - Error responses: only 404 -> `/404.html` (status 404). The site bucket
 *   policy grants `s3:ListBucket`, so S3 answers missing keys with 404, not
 *   403. 403 is deliberately not mapped: doing so would hide real
 *   access-denied errors (bad OAC config, Function URL rejections) behind the
 *   not-found page. Error responses are distribution-wide, so a 404 from the
 *   MCP Lambda would also become the HTML page; the stateless MCP server
 *   reports errors as JSON-RPC results and has no session-expiry 404s.
 * - `/mcp*` forwarding: CACHING_DISABLED + managed ALL_VIEWER_EXCEPT_HOST_HEADER.
 *   That forwards every viewer header (including `Authorization`,
 *   `Content-Type`, `Accept`, `Mcp-Session-Id`), all cookies, and all query
 *   strings, but not `Host`; a Function URL rejects requests whose Host is
 *   not its own hostname. A custom origin request policy cannot list
 *   `Authorization`, and a zero-TTL cache policy cannot put headers in the
 *   cache key. CloudFront forwards `Authorization` on POST (the MCP
 *   Streamable HTTP request path); for GET/HEAD it strips the header unless
 *   it is in the cache key. The MCP server is public and stateless, so this
 *   does not affect any current flow.
 */
export class SiteDistribution extends Construct {
  public readonly distribution: cloudfront.Distribution;
  public readonly responseHeadersPolicy: cloudfront.ResponseHeadersPolicy;

  constructor(scope: Construct, id: string, props: SiteDistributionProps) {
    super(scope, id);

    this.responseHeadersPolicy = new cloudfront.ResponseHeadersPolicy(this, "SecurityHeaders", {
      comment: "World Train Atlas security headers",
      securityHeadersBehavior: {
        strictTransportSecurity: {
          accessControlMaxAge: HSTS_MAX_AGE,
          includeSubdomains: true,
          preload: true,
          override: true,
        },
        contentSecurityPolicy: {
          contentSecurityPolicy: CONTENT_SECURITY_POLICY,
          override: true,
        },
        contentTypeOptions: { override: true },
        referrerPolicy: {
          referrerPolicy: cloudfront.HeadersReferrerPolicy.STRICT_ORIGIN_WHEN_CROSS_ORIGIN,
          override: true,
        },
        frameOptions: {
          frameOption: cloudfront.HeadersFrameOption.DENY,
          override: true,
        },
      },
    });

    // OAC origin adds the `s3:GetObject` bucket policy statement itself;
    // SiteBuckets.grantDistributionRead adds only `s3:ListBucket`.
    const siteOrigin = origins.S3BucketOrigin.withOriginAccessControl(props.siteBucket);

    const functionAssociations: cloudfront.FunctionAssociation[] = props.viewerRequestFunction
      ? [
          {
            function: props.viewerRequestFunction,
            eventType: cloudfront.FunctionEventType.VIEWER_REQUEST,
          },
        ]
      : [];

    this.distribution = new cloudfront.Distribution(this, "Distribution", {
      comment: `World Train Atlas (${props.domainName})`,
      domainNames: [props.domainName, `www.${props.domainName}`],
      certificate: props.certificate,
      minimumProtocolVersion: cloudfront.SecurityPolicyProtocol.TLS_V1_2_2021,
      httpVersion: cloudfront.HttpVersion.HTTP2_AND_3,
      enableIpv6: true,
      priceClass: cloudfront.PriceClass.PRICE_CLASS_ALL,
      defaultRootObject: "index.html",
      defaultBehavior: {
        origin: siteOrigin,
        viewerProtocolPolicy: cloudfront.ViewerProtocolPolicy.REDIRECT_TO_HTTPS,
        allowedMethods: cloudfront.AllowedMethods.ALLOW_GET_HEAD_OPTIONS,
        cachedMethods: cloudfront.CachedMethods.CACHE_GET_HEAD_OPTIONS,
        cachePolicy: cloudfront.CachePolicy.CACHING_OPTIMIZED,
        responseHeadersPolicy: this.responseHeadersPolicy,
        compress: true,
        functionAssociations,
      },
      additionalBehaviors: {
        [MCP_PATH_PATTERN]: {
          origin: new origins.FunctionUrlOrigin(props.mcpFunctionUrl, {
            readTimeout: cdk.Duration.seconds(30),
          }),
          viewerProtocolPolicy: cloudfront.ViewerProtocolPolicy.REDIRECT_TO_HTTPS,
          allowedMethods: cloudfront.AllowedMethods.ALLOW_ALL,
          cachedMethods: cloudfront.CachedMethods.CACHE_GET_HEAD,
          cachePolicy: cloudfront.CachePolicy.CACHING_DISABLED,
          originRequestPolicy: cloudfront.OriginRequestPolicy.ALL_VIEWER_EXCEPT_HOST_HEADER,
          // Same policy as the site: the CSP is harmless on JSON responses and
          // HSTS / nosniff / DENY still apply.
          responseHeadersPolicy: this.responseHeadersPolicy,
          compress: true,
        },
      },
      errorResponses: [
        {
          httpStatus: 404,
          responseHttpStatus: 404,
          responsePagePath: "/404.html",
          ttl: cdk.Duration.minutes(1),
        },
      ],
    });
  }
}
