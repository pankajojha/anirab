import * as fs from "fs";
import * as path from "path";

export const EDGE_FUNCTION_PATH = path.join(__dirname, "edge-function.js");

const EXPORTS_BLOCK = /\/\/ CF-EXPORTS-START[\s\S]*?\/\/ CF-EXPORTS-END\n?/;

/**
 * Returns the CloudFront Function source with the CommonJS export block
 * (used only by jest) removed, so the deployed cloudfront-js-2.0 code is a
 * plain script whose entry point is `function handler(event)`.
 */
export function loadEdgeFunctionCode(file: string = EDGE_FUNCTION_PATH): string {
  const source = fs.readFileSync(file, "utf8");
  if (!EXPORTS_BLOCK.test(source)) {
    throw new Error(`${file}: missing CF-EXPORTS-START/END markers`);
  }
  return source.replace(EXPORTS_BLOCK, "");
}
