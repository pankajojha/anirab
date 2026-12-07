import { describe, expect, it } from "vitest";
import { extractPayloads, toolErrorText } from "../src/extract";
import { A2UI_MEDIA_TYPE } from "../src/types";
import { FIXTURES } from "./helpers";

const A = FIXTURES.trains;
const B = FIXTURES.deals;
const C = FIXTURES.projects;

const resource = (p: unknown, mimeType = A2UI_MEDIA_TYPE) => ({
  type: "resource",
  resource: { uri: "a2ui://result", mimeType, text: JSON.stringify(p) },
});

describe("payload extraction order", () => {
  it("prefers the a2ui resource content over structuredContent and _meta.a2ui", () => {
    const result = { content: [{ type: "text", text: "2 trains" }, resource(A)], structuredContent: B, _meta: { a2ui: C } };
    expect(extractPayloads(result)).toEqual([A]);
  });

  it("falls back to structuredContent, then _meta.a2ui", () => {
    expect(extractPayloads({ content: [{ type: "text", text: "x" }], structuredContent: B, _meta: { a2ui: C } })).toEqual([B]);
    expect(extractPayloads({ content: [], _meta: { a2ui: C } })).toEqual([C]);
  });

  it("ignores resources with another media type", () => {
    expect(extractPayloads({ content: [resource(A, "text/plain")], structuredContent: B })).toEqual([B]);
  });

  it("accepts media type parameters on the resource", () => {
    expect(extractPayloads({ content: [resource(A, `${A2UI_MEDIA_TYPE}; charset=utf-8`)] })).toEqual([A]);
  });

  it("accepts a bare payload, its JSON text, and { a2ui }", () => {
    expect(extractPayloads(A)).toEqual([A]);
    expect(extractPayloads(JSON.stringify(A))).toEqual([A]);
    expect(extractPayloads({ a2ui: A })).toEqual([A]);
  });

  it("returns nothing for non-payload input", () => {
    expect(extractPayloads({ content: [{ type: "text", text: "hello" }] })).toEqual([]);
    expect(extractPayloads("not json")).toEqual([]);
    expect(extractPayloads({ root: { props: {} } })).toEqual([]);
  });
});

describe("toolErrorText", () => {
  it("joins the text content of an error result", () => {
    expect(toolErrorText({ isError: true, content: [{ type: "text", text: "unknown train slug `x`" }] })).toBe("unknown train slug `x`");
    expect(toolErrorText({ isError: true })).toBe("The tool returned an error.");
    expect(toolErrorText({ content: [] })).toBeNull();
  });
});
