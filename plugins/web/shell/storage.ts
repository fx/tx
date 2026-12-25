import { page } from "./page.ts";
import { json } from "./plain.ts";
import { demand, refused } from "./refusal.ts";

const DATABASE = "tx-faces";
const STORE = "values";

const own = (key: string): string[] => [page.marketplace, page.plugin, key];

const every = (): IDBKeyRange =>
  IDBKeyRange.bound([page.marketplace, page.plugin], [page.marketplace, page.plugin, []]);

const opened = (factory: IDBFactory): Promise<IDBDatabase> =>
  new Promise((resolve, reject) => {
    const request = factory.open(DATABASE, 1);
    request.onupgradeneeded = (): void => {
      request.result.createObjectStore(STORE);
    };
    request.onsuccess = (): void => resolve(request.result);
    request.onerror = (): void => reject(request.error);
  });

const kept = <Result>(transaction: IDBTransaction, request: IDBRequest<Result>): Promise<Result> =>
  new Promise((resolve, reject) => {
    transaction.oncomplete = (): void => resolve(request.result);
    transaction.onabort = (): void =>
      reject(transaction.error ?? "the browser's IndexedDB did not keep the change");
  });

const offered = (): IDBFactory | undefined => {
  try {
    return globalThis.indexedDB ?? undefined;
  } catch {
    return undefined;
  }
};

const within = async <Result>(
  mode: IDBTransactionMode,
  act: (store: IDBObjectStore) => IDBRequest<Result>,
): Promise<Result> => {
  const factory = offered();
  if (factory === undefined) {
    throw refused(
      "storage",
      "this target does not provide the storage capability: this browser offers no IndexedDB to keep values in",
    );
  }
  try {
    const database = await opened(factory);
    try {
      const transaction = database.transaction(STORE, mode);
      return await kept(transaction, act(transaction.objectStore(STORE)));
    } finally {
      database.close();
    }
  } catch (error) {
    throw new Error(`tx.storage failed: ${error}`, { cause: error });
  }
};

const named = (member: string, name: string, what: string): void => {
  demand("storage");
  if (!name.isWellFormed()) {
    throw refused(`storage.${member}`, `the ${what} contains an unpaired UTF-16 surrogate`);
  }
};

const text = (member: string, key: unknown): string => {
  if (typeof key !== "string") {
    throw new TypeError(`tx.storage.${member} expects a string key`);
  }
  return key;
};

const ordered = (one: string, other: string): number => {
  let at = 0;
  while (at < one.length && one[at] === other[at]) {
    at += 1;
  }
  return (one.codePointAt(at) ?? -1) - (other.codePointAt(at) ?? -1);
};

const read = async (key: string): Promise<unknown> => {
  named("read", text("read", key), "key");
  const value = await within<string | undefined>("readonly", (store) => store.get(own(key)));
  return value && JSON.parse(value);
};

const write = async (key: string, value: unknown): Promise<void> => {
  const name = text("write", key);
  const written = json(value);
  named("write", name, "key");
  await within("readwrite", (store) => store.put(written, own(name)));
};

const remove = async (key: string): Promise<void> => {
  named("remove", text("remove", key), "key");
  await within("readwrite", (store) => store.delete(own(key)));
};

const list = async (prefix = ""): Promise<readonly string[]> => {
  if (typeof prefix !== "string") {
    throw new TypeError("tx.storage.list expects a string prefix");
  }
  named("list", prefix, "prefix");
  const found = await within("readonly", (store) => store.getAllKeys(every()));
  const keys = (found as [string, string, string][]).map(([, , key]) => key);
  return Object.freeze(keys.filter((key) => key.startsWith(prefix)).toSorted(ordered));
};

export const storage: Tx["storage"] = Object.freeze({ read, write, remove, list });
