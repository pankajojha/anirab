import * as fs from "fs";
import * as path from "path";
import * as cloudfront from "aws-cdk-lib/aws-cloudfront";
import * as s3 from "aws-cdk-lib/aws-s3";
import * as s3deploy from "aws-cdk-lib/aws-s3-deployment";
import { Construct } from "constructs";
import { REPO_ROOT, shouldSkipBundling } from "./rust-lambda";
import { PRICES_KEY } from "./storage";

/** Static site output produced by `make build-site` (Dioxus SSG). */
export const SITE_DIST_DIR = path.join(REPO_ROOT, "crates", "site", "dist");
/** Tiny stand-in site used by tests and `npm run synth:offline`. */
export const PLACEHOLDER_SITE_DIR = path.join(__dirname, "..", "placeholder-site");

/** One year, immutable: only for files whose name changes when content does. */
export const IMMUTABLE_CACHE_CONTROL = "public, max-age=31536000, immutable";
/**
 * HTML and unhashed assets: browsers revalidate after 5 minutes, CloudFront
 * keeps them up to an hour. Every deploy also invalidates `/*`.
 */
export const SHORT_CACHE_CONTROL = "public, max-age=300, s-maxage=3600";

const HEX16 = "[0-9a-f]".repeat(16);
/**
 * `aws s3 sync` filter patterns (fnmatch) for content-hashed build output.
 *
 * `dx build` names its bundles `<name>-<16 hex>.<ext>`, e.g.
 * `assets/site-db50068ec7468723.js` and `assets/site_bg-7f8d9e78c5986c6d.wasm`.
 * Matching the 16-hex suffix, not just `assets/*` or `*.wasm`, keeps unhashed
 * files that change in place (`assets/boot.js`, `assets/tailwind.css`,
 * `assets/js/map.js`, `assets/geo/*.json`, `assets/flags/*.svg`, and the
 * optional unhashed `assets/litert/*` incl. its `.wasm`) out of the one-year
 * immutable cache, where a new deploy would never reach returning visitors.
 */
export const HASHED_ASSET_PATTERNS = [
  `assets/*-${HEX16}.js`,
  `assets/*-${HEX16}.wasm`,
  `assets/*-${HEX16}.css`,
];

/**
 * Keys a deployment must never prune or overwrite. `data/prices.json` is
 * written by the Refresh Lambda, not the build; `data/*` covers it and any
 * future runtime data.
 */
export const RUNTIME_DATA_PATTERNS = [PRICES_KEY, "data/*"];

/**
 * Memory for the deployment handler. The site is a few hundred static pages
 * plus a multi-MB WASM bundle and TopoJSON; 1024 MB gives the `aws s3 sync`
 * in the handler enough headroom. Both deployments use the same value so they
 * share one singleton handler Lambda.
 */
export const DEPLOYMENT_MEMORY_MB = 1024;

export interface SiteDeploymentProps {
  readonly siteBucket: s3.IBucket;
  readonly distribution: cloudfront.IDistribution;
}

/**
 * Uploads `crates/site/dist` to the site bucket with per-file Cache-Control
 * (Req 13.10). A BucketDeployment sets one Cache-Control for every file it
 * uploads, so two deployments to the same bucket root split the files with
 * sync filters:
 *
 * 1. `HashedAssets`: only {@link HASHED_ASSET_PATTERNS}, immutable for a
 *    year. `prune: false` keeps the previous deploy's bundles: HTML cached
 *    in browsers (up to 5 min) or still being served mid-deploy references
 *    the old hashes, and deleting them would break hydration. Old bundles are
 *    a few MB each and harmless; clean them up manually if they pile up.
 * 2. `Pages`: everything else, short cache, `prune: true`. Its `exclude`
 *    lists the hashed patterns and `data/*`, and `aws s3 sync --delete`
 *    never deletes destination keys matched by an exclude filter, so this
 *    prune leaves deployment 1's files and `data/prices.json` alone.
 *    It runs after deployment 1, so new HTML never points at bundles that
 *    are not uploaded yet, and it alone invalidates `/*` (one invalidation
 *    per deploy; hashed files have new names and need none).
 *
 * With context `offline=true` or `skipBundling=true` (tests, offline synth)
 * the source is `infra/placeholder-site/`, so synth works without a site
 * build. Otherwise a missing `crates/site/dist` fails synth with a message,
 * rather than deploying an empty site and pruning the live one.
 */
export class SiteDeployment extends Construct {
  public readonly hashedAssets: s3deploy.BucketDeployment;
  public readonly pages: s3deploy.BucketDeployment;
  /** Directory the deployments upload. */
  public readonly sourceDir: string;

  constructor(scope: Construct, id: string, props: SiteDeploymentProps) {
    super(scope, id);

    this.sourceDir = shouldSkipBundling(this) ? PLACEHOLDER_SITE_DIR : SITE_DIST_DIR;
    if (!fs.existsSync(path.join(this.sourceDir, "index.html"))) {
      throw new Error(
        `Site build not found at ${this.sourceDir}. Run \`make build-site\` first, ` +
          "or synth with `-c offline=true` to use the placeholder site.",
      );
    }
    const source = s3deploy.Source.asset(this.sourceDir);

    this.hashedAssets = new s3deploy.BucketDeployment(this, "HashedAssets", {
      sources: [source],
      destinationBucket: props.siteBucket,
      // Exclude everything, then re-include only hashed bundles.
      exclude: ["*", ...RUNTIME_DATA_PATTERNS],
      include: HASHED_ASSET_PATTERNS,
      prune: false,
      cacheControl: [s3deploy.CacheControl.fromString(IMMUTABLE_CACHE_CONTROL)],
      memoryLimit: DEPLOYMENT_MEMORY_MB,
    });

    this.pages = new s3deploy.BucketDeployment(this, "Pages", {
      sources: [source],
      destinationBucket: props.siteBucket,
      exclude: [...RUNTIME_DATA_PATTERNS, ...HASHED_ASSET_PATTERNS],
      prune: true,
      cacheControl: [s3deploy.CacheControl.fromString(SHORT_CACHE_CONTROL)],
      memoryLimit: DEPLOYMENT_MEMORY_MB,
      distribution: props.distribution,
      distributionPaths: ["/*"],
    });

    this.pages.node.addDependency(this.hashedAssets);
    // Upload only once the distribution exists (it is also referenced above).
    this.hashedAssets.node.addDependency(props.distribution);
  }
}
