// Type declarations for the zuqe-whatwg FormData API.
//
// These declarations match the implementation in `src/form_data.rs`.

// ---------------------------------------------------------------------------
// FormData
// ---------------------------------------------------------------------------

/**
 * An entry value: a string, or a `Blob` kept by identity (`get()` returns the
 * very blob that was appended; the filename is stored on the entry, not on the
 * blob, so there is no `File` type here).
 */
type FormDataEntryValue = string | Blob;

/**
 * WHATWG/XHR `FormData`: an ordered entry list that allows duplicate names.
 * Serializes to `multipart/form-data` when used as a request body.
 */
declare class FormData {
  /** There is no document to prefill from, so a new FormData is empty. */
  constructor();
  /** Append an entry (duplicates allowed). */
  append(name: string, value: FormDataEntryValue, filename?: string): void;
  /** Remove every entry with this name. */
  delete(name: string): void;
  /** First entry value for `name`, or null. */
  get(name: string): FormDataEntryValue | null;
  /** Every entry value for `name`. */
  getAll(name: string): FormDataEntryValue[];
  /** Whether any entry has this name. */
  has(name: string): boolean;
  /** Replace all entries for `name` with a single one. */
  set(name: string, value: FormDataEntryValue, filename?: string): void;
  /** Iterate as (value, key, formData). */
  forEach(
    callback: (
      value: FormDataEntryValue,
      key: string,
      parent: FormData,
    ) => void,
  ): void;
  /** Iterate over entry names. */
  keys(): IterableIterator<string>;
  /** Iterate over entry values. */
  values(): IterableIterator<FormDataEntryValue>;
  /** Iterate over [name, value] pairs. */
  entries(): IterableIterator<[string, FormDataEntryValue]>;
  /** Same as `entries()`. */
  [Symbol.iterator](): IterableIterator<[string, FormDataEntryValue]>;
}
