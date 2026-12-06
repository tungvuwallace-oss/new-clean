// Where the opt-in statistics come from. Watches the app's own stores instead
// of touching every screen; `track` itself drops everything unless the user
// agreed (and drops any value that is not a plain number / code word).
import { get } from "svelte/store";
import { section, toolRequest } from "./stores/ui";
import { history } from "./stores/activity";
import { appMode, textSize, flavor } from "./stores/settings";
import { cap } from "./stores/capability";
import { locale } from "./i18n";
import { onRecord } from "./diag";
import { initTelemetry, track, launches, level } from "./stores/telemetry";
import { countBucket, bytesBucket } from "./telemetry-core";

function ramTier(gb: number | undefined): string {
  if (!gb) return "unknown";
  if (gb <= 8) return "le8";
  if (gb <= 16) return "9-16";
  return "gt16";
}

let started = false;

export async function startInstrument(): Promise<void> {
  if (started) return;
  started = true;
  await initTelemetry(get(flavor));

  const appOpen = () =>
    track("app_open", {
      flavor: get(flavor),
      mode: get(appMode),
      lang: get(locale),
      text_size: get(textSize),
      launches: countBucket(get(launches)),
      ram: ramTier(get(cap)?.ram_gb),
    });
  appOpen();
  // Just agreed on the card / in Settings: count this launch too.
  let prev = get(level);
  level.subscribe((lv) => {
    if (prev === "off" && lv !== "off") appOpen();
    prev = lv;
  });

  // Screens.
  let lastSection = "";
  section.subscribe((s) => {
    if (s !== lastSection) track("screen", { name: s });
    lastSection = s;
  });

  // Tools opened (from the home screen, the command box, "Mở bằng BIZZTALK"…).
  toolRequest.subscribe((r) => {
    if (r) track("tool_open", { tool: r.tool, mode: r.mode, files: countBucket(r.opts?.files?.length ?? 0) });
  });

  // Finished work, from the activity history the app already keeps.
  let seen = get(history)[0]?.ts ?? 0;
  history.subscribe((h) => {
    for (const a of h.filter((x) => x.ts > seen).reverse()) {
      if (a.kind === "trash") track("clean_done", { n: countBucket(a.count), bytes: bytesBucket(a.bytes ?? 0) });
      else if (a.kind === "sort" || a.kind === "auto") track("sort_done", { n: countBucket(a.count), auto: a.kind === "auto" });
      else if (a.kind === "tool") track("tool_done", { n: countBucket(a.count), ok: !a.note?.toLowerCase().includes("lỗi") });
      else if (a.kind === "undo") track("feature", { name: "undo" });
    }
    seen = Math.max(seen, h[0]?.ts ?? 0);
  });

  // Settings people actually pick.
  const watchSetting = (key: string, s: { subscribe: (cb: (v: string) => void) => () => void }) => {
    let first = true;
    s.subscribe((v) => {
      if (!first) track("setting", { key, value: String(v) });
      first = false;
    });
  };
  watchSetting("mode", appMode);
  watchSetting("text_size", textSize);
  watchSetting("lang", locale);

  // Errors: where (basic) and a scrubbed message (detailed).
  onRecord((text) => {
    const where = get(section);
    track("error", { where });
    track("error_detail", { where, msg: text });
  });
}
