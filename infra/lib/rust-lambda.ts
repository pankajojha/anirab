import * as path from "path";
import * as lambda from "aws-cdk-lib/aws-lambda";
import { RustFunction } from "cargo-lambda-cdk";
import { Construct } from "constructs";

/** Repository root (infra/lib -> ../..). */
export const REPO_ROOT = path.join(__dirname, "..", "..");
/** Placeholder asset used when Rust bundling is skipped. */
export const PLACEHOLDER_CODE_DIR = path.join(__dirname, "..", "placeholder-lambda");

/**
 * True when Rust bundling should be skipped: context `skipBundling=true`, or
 * `offline=true` (used by `npm run synth:offline` and the tests). Production
 * synth/deploy leaves both unset so `RustFunction` compiles with cargo-lambda.
 */
export function shouldSkipBundling(scope: Construct): boolean {
  const flag = (key: string) => {
    const v = scope.node.tryGetContext(key);
    return v === true || v === "true";
  };
  return flag("skipBundling") || flag("offline");
}

export interface RustLambdaProps
  extends Omit<lambda.FunctionOptions, "architecture"> {
  /** Crate directory relative to the repository root, e.g. "crates/mcp". */
  readonly crateDir: string;
  /** Binary name built by the crate. */
  readonly binaryName: string;
}

/**
 * Creates an arm64 `provided.al2023` Lambda from a Rust crate. With bundling
 * skipped, it uses a placeholder `bootstrap` asset so synth and tests need
 * neither cargo-lambda nor zig; the resulting template is otherwise identical.
 */
export function rustLambda(scope: Construct, id: string, props: RustLambdaProps): lambda.Function {
  const { crateDir, binaryName, ...options } = props;
  if (shouldSkipBundling(scope)) {
    return new lambda.Function(scope, id, {
      ...options,
      runtime: lambda.Runtime.PROVIDED_AL2023,
      architecture: lambda.Architecture.ARM_64,
      handler: "bootstrap",
      code: lambda.Code.fromAsset(PLACEHOLDER_CODE_DIR),
    });
  }
  return new RustFunction(scope, id, {
    ...options,
    runtime: "provided.al2023",
    manifestPath: path.join(REPO_ROOT, crateDir, "Cargo.toml"),
    binaryName,
    bundling: { architecture: lambda.Architecture.ARM_64 },
  });
}
