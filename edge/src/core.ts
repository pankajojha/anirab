// Bridge to the Rust edge core (`crates/edge`), compiled to a plain Wasm
// module with no imports. Each call writes one JSON document into Wasm
// memory and reads one back (u32 little-endian length + UTF-8 JSON).

export interface CoreExports {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  dealloc(ptr: number, cap: number): void;
  call(ptr: number, len: number): number;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

export class EdgeCore {
  private exports: CoreExports | null = null;

  constructor(private readonly module: WebAssembly.Module) {}

  private instance(): CoreExports {
    if (!this.exports) {
      const inst = new WebAssembly.Instance(this.module, {});
      this.exports = inst.exports as unknown as CoreExports;
    }
    return this.exports;
  }

  /** Runs one call. A Rust panic traps; the instance is then discarded. */
  call<T = unknown>(input: unknown): T {
    const ex = this.instance();
    const bytes = encoder.encode(JSON.stringify(input));
    const inPtr = ex.alloc(bytes.length);
    try {
      new Uint8Array(ex.memory.buffer, inPtr, bytes.length).set(bytes);
      const outPtr = ex.call(inPtr, bytes.length);
      const len = new DataView(ex.memory.buffer).getUint32(outPtr, true);
      const text = decoder.decode(new Uint8Array(ex.memory.buffer, outPtr + 4, len));
      ex.dealloc(outPtr, len + 4);
      const value = JSON.parse(text) as T & { error?: string };
      if (value && typeof value === "object" && "error" in value && value.error) {
        throw new Error(`edge core: ${value.error}`);
      }
      return value;
    } catch (err) {
      if (err instanceof WebAssembly.RuntimeError) this.exports = null;
      throw err;
    } finally {
      try {
        ex.dealloc(inPtr, Math.max(bytes.length, 1));
      } catch {
        /* instance trapped */
      }
    }
  }
}
