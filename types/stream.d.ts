// Type declarations for the zuqe-whatwg stream API.
//
// These declarations match the implementation in `src/stream/mod.rs`.

// ---------------------------------------------------------------------------
// ReadableStream
// ---------------------------------------------------------------------------

/** Options shared by `pipeTo()` and `pipeThrough()`. */
interface PipeOptions {
  preventClose?: boolean;
  preventAbort?: boolean;
  preventCancel?: boolean;
  /** Pipe cancellation signal; a non-signal value rejects with a `TypeError`. */
  signal?: AbortSignal;
}

/** WhatWG ReadableStream — a source of data that can be read chunk by chunk. */
declare class ReadableStream<T = any> {
  constructor(
    underlyingSource?: UnderlyingSource<T>,
    strategy?: QueuingStrategy<T>,
  );

  /** Whether the stream is locked to a reader. */
  readonly locked: boolean;

  /** Stream state (runtime extension; not part of the WHATWG API). */
  readonly state: "readable" | "closed" | "errored";

  /** Create a reader and lock the stream. */
  getReader(): ReadableStreamDefaultReader<T>;

  /**
   * Create a BYOB reader. Only valid on a byte stream (`type: "bytes"`);
   * the reader's `read(view)` fills caller-provided buffers.
   */
  getReader(options: { mode: "byob" }): ReadableStreamBYOBReader;

  /** Cancel the stream, optionally with a reason. Rejects with a `TypeError` if the stream is locked. */
  cancel(reason?: any): Promise<void>;

  /** Pipe the stream through a transform and into a writable destination. */
  pipeThrough<R>(
    transform: { readable: ReadableStream<R>; writable: WritableStream<T> },
    options?: PipeOptions,
  ): ReadableStream<R>;

  /** Pipe the stream to a writable stream (rejects rather than throwing). */
  pipeTo(dest: WritableStream<T>, options?: PipeOptions): Promise<void>;

  /** Split the stream into two independent branches. */
  tee(): [ReadableStream<T>, ReadableStream<T>];

  /** Async iterator over the stream's chunks (same as `[Symbol.asyncIterator]`). */
  values(): AsyncIterableIterator<T>;

  /** Async iterator over stream chunks (spans multiple reads). */
  [Symbol.asyncIterator](): AsyncIterableIterator<T>;

  /** Convert an iterable (sync or async) of chunks into a stream; the source must be an object. */
  static from<R>(
    asyncIterable: AsyncIterable<R> | Iterable<R>,
  ): ReadableStream<R>;
}

/** Options for constructing a ReadableStream. */
interface UnderlyingSource<T = any> {
  start?: (controller: ReadableStreamDefaultController<T>) => void;
  pull?: (controller: ReadableStreamDefaultController<T>) => void;
  cancel?: (reason?: any) => void;
  /**
   * `"bytes"` selects a byte stream (BYOB-readable). `"owning"` is treated as
   * a non-byte (default) stream; any other value throws a `TypeError`.
   */
  type?: "bytes" | "owning";
  /**
   * Byte-stream chunk size hint (only read for `type: "bytes"`). `0` throws a
   * `TypeError`; otherwise the number is truncated to an unsigned integer.
   */
  autoAllocateChunkSize?: number;
}

/** Default reader for a ReadableStream. */
declare class ReadableStreamDefaultReader<T = any> {
  /** Lock the stream and create a reader. */
  constructor(stream: ReadableStream<T>);

  /** Read the next chunk (or signal done). */
  read(): Promise<ReadableStreamReadResult<T>>;

  /** Cancel the stream. */
  cancel(reason?: any): Promise<void>;

  /** Release the lock, allowing another reader. */
  releaseLock(): void;

  /** Fulfils when the stream closes, rejects when it errors. */
  readonly closed: Promise<void>;
}

/**
 * BYOB ("bring your own buffer") reader for a byte stream: `read(view)` fills
 * the caller's buffer instead of allocating a new chunk.
 */
declare class ReadableStreamBYOBReader {
  /** Lock a byte stream (`type: "bytes"`) and create a BYOB reader. */
  constructor(stream: ReadableStream<Uint8Array>);

  /** Read into `view`; the result's `value` is a view over the filled bytes. */
  read(
    view: ArrayBufferView,
    options?: { min?: number },
  ): Promise<ReadableStreamReadResult<Uint8Array>>;

  /** Cancel the stream (rejects with a `TypeError` if the reader was released). */
  cancel(reason?: any): Promise<void>;

  /** Release the lock. */
  releaseLock(): void;

  /** Fulfils when the stream closes, rejects when it errors. */
  readonly closed: Promise<void>;
}

/** Result of a stream read. */
interface ReadableStreamReadResult<T> {
  value: T | undefined;
  done: boolean;
}

/** Controller for a ReadableStream (exposed to the underlying source). */
declare class ReadableStreamDefaultController<T = any> {
  private constructor();

  /** Enqueue a chunk. */
  enqueue(chunk: T): void;
  /**
   * Runtime extension: `enqueue(chunk, { transfer })` on an `"owning"` stream
   * neuters the listed buffers and enqueues the transferred copy. `transfer`
   * on a non-owning stream throws a `TypeError`.
   */
  enqueue(chunk: T, options: { transfer?: ArrayBuffer[] }): void;

  /** Close the stream (no more data). */
  close(): void;

  /** Signal an error. */
  error(e?: any): void;

  /** The desired size to fill the internal buffer. */
  readonly desiredSize: number | null;
}

/**
 * Controller handed to a byte stream's underlying source
 * (`new ReadableStream({ type: "bytes" })`).
 */
declare class ReadableByteStreamController {
  private constructor();

  /** Enqueue bytes; a pending BYOB read is filled first. */
  enqueue(chunk: ArrayBufferView): void;

  /** Close the stream. Errors if a pending BYOB read is partially filled. */
  close(): void;

  /** Signal an error. */
  error(e?: any): void;

  /** The desired size to fill the internal buffer. */
  readonly desiredSize: number | null;

  /** The pending BYOB request, or null when none is outstanding. */
  readonly byobRequest: ReadableStreamBYOBRequest | null;
}

/** A byte stream's pending request for the source to fill a view. */
declare class ReadableStreamBYOBRequest {
  private constructor();

  /** The view to fill, or null once it has been responded to. */
  readonly view: ArrayBufferView | null;

  /** Report that `bytesWritten` bytes were written into `view`. */
  respond(bytesWritten: number): void;

  /** Respond with a different view over the same buffer. */
  respondWithNewView(view: ArrayBufferView): void;
}

// ---------------------------------------------------------------------------
// WritableStream
// ---------------------------------------------------------------------------

/** WhatWG WritableStream — a destination for data. */
declare class WritableStream<T = any> {
  constructor(
    underlyingSink?: UnderlyingSink<T>,
    strategy?: QueuingStrategy<T>,
  );

  /** Whether the stream is locked to a writer. */
  readonly locked: boolean;

  /** Create a writer and lock the stream. */
  getWriter(): WritableStreamDefaultWriter<T>;

  /**
   * Abort the stream with a reason. Rejects with a `TypeError` when the stream
   * is already locked (another writer holds it); the underlying sink's
   * `abort(reason)` then runs.
   */
  abort(reason?: any): Promise<void>;

  /** Close and signal no more writes. Rejects with a `TypeError` if the stream is locked. */
  close(): Promise<void>;
}

/** Options for constructing a WritableStream. */
interface UnderlyingSink<T = any> {
  start?: (controller: WritableStreamDefaultController) => void;
  write?: (chunk: T, controller: WritableStreamDefaultController) => void;
  close?: () => void;
  abort?: (reason?: any) => void;
  /**
   * Validated only: any non-nullish value throws a `RangeError` ("bytes
   * streams are not implemented"); leave it undefined.
   */
  type?: never;
}

/** Default writer for a WritableStream. */
declare class WritableStreamDefaultWriter<T = any> {
  /** Lock the stream and create a writer. */
  constructor(stream: WritableStream<T>);

  /** Write a chunk (rejects with a `TypeError` on a released writer). */
  write(chunk: T): Promise<void>;

  /** Close the writer (and the stream). Rejects with a `TypeError` on a released writer. */
  close(): Promise<void>;

  /** Abort the stream (rejects with a `TypeError` on a released writer). */
  abort(reason?: any): Promise<void>;

  /** Release the lock. */
  releaseLock(): void;

  /** Fulfils when the stream closes, rejects when it errors. */
  readonly closed: Promise<void>;

  /** Fulfils when the writer is ready for the next write. */
  readonly ready: Promise<void>;

  /** The desired size to fill the internal buffer. */
  readonly desiredSize: number | null;
}

/** Controller for a WritableStream (exposed to the underlying sink). */
declare class WritableStreamDefaultController {
  private constructor();
  error(e?: any): void;
  /** Aborts with the stream: aborted when the stream is aborted. */
  readonly signal: AbortSignal;
}

// ---------------------------------------------------------------------------
// TransformStream
// ---------------------------------------------------------------------------

/** WhatWG TransformStream — transforms data passing from readable to writable. */
declare class TransformStream<T = any, R = any> {
  constructor(
    transformer?: Transformer<T, R>,
    writableStrategy?: QueuingStrategy<T>,
    readableStrategy?: QueuingStrategy<R>,
  );

  /** The readable side. */
  readonly readable: ReadableStream<R>;
  /** The writable side. */
  readonly writable: WritableStream<T>;
}

/** Options for constructing a TransformStream. */
interface Transformer<T = any, R = any> {
  start?: (controller: TransformStreamDefaultController<R>) => void;
  transform?: (
    chunk: T,
    controller: TransformStreamDefaultController<R>,
  ) => void;
  flush?: (controller: TransformStreamDefaultController<R>) => void;
  cancel?: (reason?: any) => void;
  readableType?: never;
  writableType?: never;
}

/** Controller for a TransformStream. */
declare class TransformStreamDefaultController<R = any> {
  private constructor();

  /** Enqueue a chunk to the readable side. */
  enqueue(chunk: R): void;

  /** Signal an error. */
  error(reason?: any): void;

  /** Terminate the stream — no more data on readable. */
  terminate(): void;

  /** The desired size to fill the internal buffer. */
  readonly desiredSize: number | null;
}

// ---------------------------------------------------------------------------
// Queuing strategies
// ---------------------------------------------------------------------------

/** WhatWG QueuingStrategy — determines how chunks are counted for backpressure. */
interface QueuingStrategy<T = any> {
  /**
   * Backpressure threshold. A negative or `NaN` value throws a `RangeError`;
   * omitted means the stream's default (1 for the stream constructors).
   */
  highWaterMark?: number;
  /** Chunk sizer; a present but non-callable value throws a `TypeError`. */
  size?: (chunk: T) => number;
}

/** Strategy that sizes chunks by byte length. */
declare class ByteLengthQueuingStrategy<
  T extends ArrayBufferView = ArrayBufferView,
> {
  constructor(init: { highWaterMark: number });
  highWaterMark: number;
  size(chunk: T): number;
}

/** Strategy that counts each chunk as 1. */
declare class CountQueuingStrategy {
  constructor(init: { highWaterMark: number });
  highWaterMark: number;
  size(): number;
}
