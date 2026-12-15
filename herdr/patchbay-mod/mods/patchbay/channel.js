// Shared state channel between the Patchbay panel and its overlay dialogs (install, remove, audit, team).
// Overlays hand long-running mutations to the panel through this channel because an overlay's tasks stop on close.

const REQUEST_KEY = "patchbay.request.v1";
const NOTICE_KEY = "patchbay.notice.v1";
const LOCK_KEY = "patchbay.locks.v1";
const LOCK_TTL_MS = 120000;

export function createChannel({ shared, setShared }) {
  const machineKey = (on) => on || "local";

  const locks = () => {
    const raw = shared(LOCK_KEY);
    return raw && typeof raw === "object" ? { ...raw } : {};
  };

  return {
    sendRequest(req) {
      setShared(REQUEST_KEY, { ...req, id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`, at: Date.now() });
    },
    peekRequest() {
      const req = shared(REQUEST_KEY);
      return req && typeof req === "object" ? req : null;
    },
    clearRequest(id) {
      const current = shared(REQUEST_KEY);
      if (!current || (id && current.id !== id)) return;
      setShared(REQUEST_KEY, null);
    },
    postNotice(kind, text) {
      setShared(NOTICE_KEY, { kind, text, at: Date.now() });
    },
    notice() {
      const n = shared(NOTICE_KEY);
      return n && typeof n === "object" ? n : null;
    },
    clearNotice() {
      setShared(NOTICE_KEY, null);
    },
    isLocked(on) {
      const ts = locks()[machineKey(on)];
      return typeof ts === "number" && Date.now() - ts < LOCK_TTL_MS;
    },
    acquire(on) {
      const all = locks();
      all[machineKey(on)] = Date.now();
      setShared(LOCK_KEY, all);
    },
    touch(on) {
      const all = locks();
      if (machineKey(on) in all) {
        all[machineKey(on)] = Date.now();
        setShared(LOCK_KEY, all);
      }
    },
    release(on) {
      const all = locks();
      delete all[machineKey(on)];
      setShared(LOCK_KEY, all);
    },
  };
}
