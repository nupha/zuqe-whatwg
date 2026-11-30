// Type declarations for the zuqe-whatwg console API.
//
// These declarations match the implementation in `src/console.rs`.

// ---------------------------------------------------------------------------
// console
// ---------------------------------------------------------------------------

declare namespace console {
  function log(...args: any[]): void;
  function debug(...args: any[]): void;
  function info(...args: any[]): void;
  function warn(...args: any[]): void;
  function error(...args: any[]): void;
  function assert(condition?: boolean, ...args: any[]): void;
  function trace(...args: any[]): void;
  function dir(obj: any, ...args: any[]): void;
  function dirxml(obj: any, ...args: any[]): void;
  function count(label?: string): void;
  function countReset(label?: string): void;
  function time(label?: string): void;
  /**
   * Log the elapsed time for `label` (default `"default"`). If the label has no
   * running timer, prints a "Timer '<label>' does not exist" diagnostic.
   */
  function timeLog(label?: string, ...args: any[]): void;
  /**
   * Stop the timer for `label` (default `"default"`) and log its elapsed time.
   */
  function timeEnd(label?: string): void;
  function group(...args: any[]): void;
  function groupCollapsed(...args: any[]): void;
  function groupEnd(): void;
  function clear(): void;
  function table(data: any, ...args: any[]): void;
}
