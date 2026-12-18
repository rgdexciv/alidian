// Text kept in the browser between visits, in IndexedDB: unlike local
// storage it holds projects of any size a visit makes. Each call opens the
// database and closes it again, so nothing holds it open.

const DB = "alidian";
const STORE = "kept";

function opened(): Promise<IDBDatabase> {
  return new Promise((done, fail) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onsuccess = () => done(request.result);
    request.onerror = () => fail(request.error ?? new Error("The browser's database could not be opened."));
    request.onblocked = () => fail(new Error("The browser's database is busy."));
  });
}

async function within<T>(mode: IDBTransactionMode, act: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await opened();
  try {
    return await new Promise<T>((done, fail) => {
      const tx = db.transaction(STORE, mode);
      const request = act(tx.objectStore(STORE));
      tx.oncomplete = () => done(request.result);
      tx.onerror = () => fail(tx.error ?? new Error("The browser's database refused the change."));
      tx.onabort = () => fail(tx.error ?? new Error("The browser's database gave up."));
    });
  } finally {
    db.close();
  }
}

/** Keep a text under a name. */
export async function keep(name: string, text: string): Promise<void> {
  await within("readwrite", (store) => store.put(text, name));
}

/** The text kept under a name, or null. */
export async function recall(name: string): Promise<string | null> {
  const value: unknown = await within("readonly", (store) => store.get(name));
  return typeof value === "string" ? value : null;
}

/** Forget what is kept under a name. */
export async function forget(name: string): Promise<void> {
  await within("readwrite", (store) => store.delete(name));
}
