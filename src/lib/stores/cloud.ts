// Local AI step 6: advanced mode — the user's own API key, OFF by default.
// Every request shows a consent dialog listing exactly what will be sent and
// where; nothing is sent unless the user presses "Gửi lần này".
import { writable, get } from "svelte/store";
import { cloudConfigGet, cloudAnswer, type CloudPublic } from "../bridge";

export const cloudCfg = writable<CloudPublic>({ configured: false, base_url: "", host: "", model: "" });
/** Use the cloud model for the next questions (per app run, never saved). */
export const cloudMode = writable<boolean>(false);

export async function loadCloud(): Promise<void> {
  try {
    cloudCfg.set(await cloudConfigGet());
  } catch {
    /* keep defaults */
  }
  if (!get(cloudCfg).configured) cloudMode.set(false);
}

export const cloudOn = () => get(cloudMode) && get(cloudCfg).configured;

export interface ConsentAsk {
  host: string;
  model: string;
  sources: string[];
  chars: number;
  question: string;
  resolve: (ok: boolean) => void;
}
export const consentAsk = writable<ConsentAsk | null>(null);

/** Unique source file names out of context labels like "a.pdf · Trang 3". */
export function sourceNames(contexts: { source: string }[]): string[] {
  const out: string[] = [];
  for (const c of contexts) {
    const n = c.source.split(" · ")[0].trim();
    if (n && n !== "cách trích dẫn" && !out.includes(n)) out.push(n);
  }
  return out;
}

export function askConsent(question: string, contexts: { text: string; source: string }[]): Promise<boolean> {
  const cfg = get(cloudCfg);
  return new Promise((resolve) => {
    consentAsk.set({
      host: cfg.host,
      model: cfg.model,
      sources: sourceNames(contexts),
      chars: contexts.reduce((n, c) => n + c.text.length, 0) + question.length,
      question,
      resolve: (ok) => {
        consentAsk.set(null);
        resolve(ok);
      },
    });
  });
}

/** Send to the cloud model after consent; throws a plain message if declined. */
export async function cloudAsk(question: string, contexts: { text: string; source: string }[], history: string, summarize: boolean): Promise<string> {
  if (!(await askConsent(question, contexts))) {
    throw new Error("Bạn đã chọn không gửi — câu hỏi và tài liệu không rời khỏi máy.");
  }
  return await cloudAnswer(question, contexts, history, summarize);
}
