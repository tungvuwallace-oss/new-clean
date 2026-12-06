// Home screen: what BIZZTALK did for the user this calendar month.
import type { Activity } from "./stores/activity";

export interface MonthSummary {
  month: number; // 1–12
  trashBytes: number;
  trashFiles: number;
  sorted: number;
  tools: number;
}

export function monthSummary(list: Activity[], now = new Date()): MonthSummary {
  const start = new Date(now.getFullYear(), now.getMonth(), 1).getTime();
  const out: MonthSummary = { month: now.getMonth() + 1, trashBytes: 0, trashFiles: 0, sorted: 0, tools: 0 };
  for (const a of list) {
    if (a.ts < start) continue;
    if (a.kind === "trash") {
      out.trashBytes += a.bytes ?? 0;
      out.trashFiles += a.count;
    } else if (a.kind === "sort" || a.kind === "auto") out.sorted += a.count;
    else if (a.kind === "tool") out.tools += 1;
  }
  return out;
}

