import { getNativeLib } from "./ffi.js";

const handleRegistry = new FinalizationRegistry<bigint>((handle) => {
  if (handle !== 0n) {
    getNativeLib().symbols.bp_dispose_handle(handle);
  }
});

/**
 * Base class for Rust-backed handles with deterministic `[Symbol.dispose]()`
 * cleanup and a `FinalizationRegistry` GC fallback.
 */
export abstract class NativeHandle implements Disposable {
  #handle: bigint;
  #disposed = false;

  protected constructor(handle: bigint) {
    if (handle === 0n) {
      throw new Error("Cannot wrap null native handle (0n)");
    }
    this.#handle = handle;
    handleRegistry.register(this, handle, this);
  }

  protected get handle(): bigint {
    if (this.#disposed) {
      throw new Error(`${this.constructor.name} handle has already been disposed`);
    }
    return this.#handle;
  }

  get disposed(): boolean {
    return this.#disposed;
  }

  dispose(): void {
    if (this.#disposed) {
      return;
    }
    this.#disposed = true;
    const h = this.#handle;
    this.#handle = 0n;
    handleRegistry.unregister(this);
    getNativeLib().symbols.bp_dispose_handle(h);
  }

  [Symbol.dispose](): void {
    this.dispose();
  }
}
