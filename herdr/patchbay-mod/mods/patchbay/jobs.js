// Shell execution, detached long-running jobs, and remote concurrency limiting.
// Herdr enforces a 30s timeout and a 16-exec limit per machine; remote sessions queue to at most 4 in-flight calls.

import { FIND_PATCHBAY, NOT_RUN } from "./model.js";

const REMOTE_LIMIT = 4;

// Wraps an async function with a simple FIFO concurrency limit.
function createLimiter(max) {
  let active = 0;
  const queue = [];
  const next = () => {
    if (active >= max || queue.length === 0) return;
    active += 1;
    const { fn, resolve, reject } = queue.shift();
    Promise.resolve()
      .then(fn)
      .then(resolve, reject)
      .finally(() => {
        active -= 1;
        next();
      });
  };
  return (fn) =>
    new Promise((resolve, reject) => {
      queue.push({ fn, resolve, reject });
      next();
    });
}

// Detached runner script: drops HC_SCOPE so Herdr doesn't kill the process group after 30s,
// writes stdout/stderr/exit-code into a temp folder, and prints that folder path immediately.
const START_DETACHED = `
${FIND_PATCHBAY}
bin="$(find_patchbay)" || { printf 'patchbay not found\\n' >&2; exit 127; }
dir="$(mktemp -d "\${TMPDIR:-/tmp}/patchbay-herdr.XXXXXX")" || exit 1
(
  unset HC_SCOPE
  "$bin" "$@" >"$dir/out" 2>"$dir/err"
  printf '%s\\n' "$?" >"$dir/code.tmp"
  mv "$dir/code.tmp" "$dir/code"
) </dev/null >/dev/null 2>&1 &
printf '%s\\n' "$dir"
`;

const POLL_DETACHED = `
dir="$1"
[ -d "$dir" ] || { printf 'MISSING\\n'; exit 0; }
if [ -f "$dir/code" ]; then
  code="$(cat "$dir/code")"
  printf 'DONE:%s\\n' "$code"
  exit 0
fi
printf 'RUNNING\\n'
`;

const CLEAN_DETACHED = `
dir="$1"
case "$dir" in
  */patchbay-herdr.*) rm -rf "$dir" ;;
esac
`;

export function createRunner({ execSh, readText }) {
  return {
    session() {
      const limiters = new Map();
      const runScoped = (on, fn) => {
        if (!on) return fn();
        let lim = limiters.get(on);
        if (!lim) {
          lim = createLimiter(REMOTE_LIMIT);
          limiters.set(on, lim);
        }
        return lim(fn);
      };

      const sh = (script, args = [], opt = {}) =>
        runScoped(opt.on ?? null, () => execSh(script, args, opt));

      const run = (patchbayArgs, opt = {}) => {
        const script = `${FIND_PATCHBAY}\nbin="$(find_patchbay)" || exit 127\nexec "$bin" "$@"`;
        return sh(script, patchbayArgs, opt);
      };

      // Detached job for git-backed commands (check, update, add, teams check/update) that may exceed 30s.
      const job = async (patchbayArgs, opt = {}) => {
        const sleep = opt.sleep;
        const on = opt.on ?? null;
        const cwd = opt.cwd ?? null;
        const started = await sh(START_DETACHED, patchbayArgs, { on, cwd });
        if (started.code !== 0) return started;
        const dir = started.stdout.trim();
        if (!dir) {
          return { code: NOT_RUN, stdout: "", stderr: "failed to create detached job directory" };
        }
        try {
          const deadline = Date.now() + (opt.timeoutMs ?? 180000);
          while (Date.now() < deadline) {
            if (sleep) await sleep(350);
            const polled = await sh(POLL_DETACHED, [dir], { on });
            const line = polled.stdout.trim();
            if (line.startsWith("DONE:")) {
              const code = Number(line.slice(5)) || 0;
              const [stdout, stderr] = await Promise.all([
                readText(`${dir}/out`, on).catch(() => ""),
                readText(`${dir}/err`, on).catch(() => ""),
              ]);
              return { code, stdout: stdout ?? "", stderr: stderr ?? "" };
            }
            if (line === "MISSING") {
              return { code: NOT_RUN, stdout: "", stderr: "detached job exited unexpectedly" };
            }
          }
          return { code: NOT_RUN, stdout: "", stderr: "command timed out" };
        } finally {
          sh(CLEAN_DETACHED, [dir], { on }).catch(() => {});
        }
      };

      return { sh, run, job };
    },
  };
}
