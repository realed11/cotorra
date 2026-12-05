import { invoke } from "@tauri-apps/api/core";

declare global {
  interface Window {
    /** Set by the script in `index.html` that sends uncaught errors to the log. */
    __errorsAreReported?: boolean;
  }
}

const reported = new Set<string>();

/** Logs `message` once: a blocked resource in a render loop is one line. */
const report = (message: string) => {
  if (reported.has(message)) return;
  reported.add(message);
  void invoke("report_frontend_error", { message }).catch(() => {});
};

/**
 * Sends what the content policy (`app.security.csp` in `tauri.conf.json`)
 * blocks to the app log. A blocked image, sound or request otherwise fails
 * without a trace, in a window nobody can open the inspector of.
 *
 * Only where the resource came from is logged (`asset://localhost`, not the
 * file's path), plus the rule that blocked it.
 *
 * `inlineReporter` says the page has the inline script that reports uncaught
 * errors. The policy blocks that script if its hash is ever missing, before
 * this module can hear of it, so its absence is reported here.
 */
export const watchContentPolicy = ({
  inlineReporter,
}: {
  inlineReporter: boolean;
}) => {
  document.addEventListener("securitypolicyviolation", (event) => {
    const source = event.blockedURI.split("/").slice(0, 3).join("/");
    report(
      `Content policy blocked ${source || "an inline resource"} (${event.effectiveDirective})`,
    );
  });
  if (inlineReporter && !window.__errorsAreReported) {
    report("The script that reports uncaught errors did not run");
  }
};
