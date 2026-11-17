// Type declarations for the zuqe-whatwg event emitter API.

declare class EventEmitter {
  addListener(event: string, listener: (...args: unknown[]) => void): this;
  on(event: string, listener: (...args: unknown[]) => void): this;
  once(event: string, listener: (...args: unknown[]) => void): this;
  removeListener(event: string, listener: (...args: unknown[]) => void): this;
  off(event: string, listener: (...args: unknown[]) => void): this;
  emit(event: string, ...args: unknown[]): boolean;
  removeAllListeners(event?: string): this;
  listeners(event: string): Function[];
  listenerCount(event: string): number;
  eventNames(): string[];
}
