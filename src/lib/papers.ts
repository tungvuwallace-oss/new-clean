// "Giấy tờ & hạn": recognise Vietnamese papers that expire (CCCD, hộ chiếu, bằng lái,
// bảo hiểm xe, đăng kiểm, thẻ BHYT, visa, hợp đồng) from their text, find the
// expiry date, and decide when to remind. Pure logic — no I/O — so it is tested.
// Nothing here keeps ID numbers or names: only the kind, the date and a label.

export type PaperKind = "cccd" | "passport" | "license" | "insurance" | "inspection" | "bhyt" | "visa" | "contract" | "other";

export interface Paper {
  id: string;
  kind: PaperKind;
  /** What the user calls it: "CCCD của mẹ", "Bảo hiểm xe Vision". */
  label: string;
  /** YYYY-MM-DD, or null when it does not expire ("Không thời hạn"). */
  expires: string | null;
  /** The file it was read from (optional). */
  path?: string;
  note?: string;
  added: number;
  /** Reminder thresholds (days before) already shown. */
  notified?: number[];
}

export const KIND_LABEL: Record<PaperKind, string> = {
  cccd: "Căn cước / CCCD",
  passport: "Hộ chiếu",
  license: "Giấy phép lái xe",
  insurance: "Bảo hiểm xe",
  inspection: "Đăng kiểm xe",
  bhyt: "Thẻ bảo hiểm y tế",
  visa: "Visa / thị thực",
  contract: "Hợp đồng",
  other: "Giấy tờ khác",
};

export const KIND_ICON: Record<PaperKind, string> = {
  cccd: "🪪", passport: "🛂", license: "🚗", insurance: "🛡️", inspection: "🔧", bhyt: "🏥", visa: "✈️", contract: "📝", other: "📄",
};

/** Days before expiry to remind. Passports need months (many countries want 6 months left). */
export const REMIND_DAYS: Record<PaperKind, number[]> = {
  cccd: [60, 14, 3],
  passport: [180, 60, 14],
  license: [60, 14, 3],
  insurance: [30, 7, 1],
  inspection: [30, 7, 1],
  bhyt: [30, 7, 1],
  visa: [60, 14, 3],
  contract: [60, 30, 7],
  other: [30, 7, 1],
};

/** Where and how to renew — plain Vietnamese. */
export const RENEW_HINT: Record<PaperKind, string> = {
  cccd: "Làm lại tại công an phường/xã, hoặc đặt lịch trên ứng dụng VNeID. Căn cước phải đổi khi đủ 25, 40 và 60 tuổi.",
  passport: "Làm online trên Cổng dịch vụ công Bộ Công an hoặc tại phòng Quản lý xuất nhập cảnh. Nhiều nước yêu cầu hộ chiếu còn hạn ít nhất 6 tháng.",
  license: "Đổi trên Cổng dịch vụ công / VNeID hoặc tại nơi cấp giấy phép lái xe. Nên đổi trước khi hết hạn để không phải thi lại.",
  insurance: "Mua lại bảo hiểm bắt buộc tại đại lý, cây xăng, ngân hàng hoặc ứng dụng bảo hiểm — mua online được, nhận giấy chứng nhận điện tử.",
  inspection: "Đặt lịch trước ở trung tâm đăng kiểm gần nhà; mang giấy đăng ký xe và bảo hiểm còn hạn.",
  bhyt: "Gia hạn tại UBND xã/phường, bưu điện, đại lý thu BHYT, hoặc xem thẻ trên ứng dụng VssID.",
  visa: "Gia hạn trước ngày hết hạn để tránh bị phạt ở quá hạn.",
  contract: "Trao đổi gia hạn hoặc ký hợp đồng mới với bên kia trước khi hết hạn.",
  other: "Kiểm tra cách gia hạn với nơi đã cấp giấy tờ.",
};

/** Lowercase, no Vietnamese accents (đ → d), single spaces — OCR text is messy. */
export function fold(s: string): string {
  return s
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/đ/g, "d")
    .replace(/Đ/g, "D")
    .toLowerCase()
    .replace(/\s+/g, " ");
}

const MONTHS: Record<string, number> = { jan: 1, feb: 2, mar: 3, apr: 4, may: 5, jun: 6, jul: 7, aug: 8, sep: 9, oct: 10, nov: 11, dec: 12 };

function iso(y: number, m: number, d: number): string | null {
  if (y < 1950 || y > 2100 || m < 1 || m > 12 || d < 1 || d > 31) return null;
  const dt = new Date(Date.UTC(y, m - 1, d));
  if (dt.getUTCMonth() !== m - 1) return null; // 31/02
  return `${y}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
}

/** Every date in (folded) text, in order: 15/08/2031, 15-08-2031, 15.08.2031, "ngay 15 thang 8 nam 2031", "15 AUG 2031". */
export function findDates(t: string): { at: number; end: number; date: string }[] {
  const out: { at: number; end: number; date: string }[] = [];
  const res: [RegExp, (m: RegExpExecArray) => string | null][] = [
    [/\b(\d{1,2})\s?[/.-]\s?(\d{1,2})\s?[/.-]\s?(\d{4})\b/g, (m) => iso(+m[3], +m[2], +m[1])],
    [/ngay\s+(\d{1,2})\s+thang\s+(\d{1,2})\s+nam\s+(\d{4})/g, (m) => iso(+m[3], +m[2], +m[1])],
    [/\b(\d{1,2})\s+(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?(?:\/[a-z]+)?\s+(\d{4})\b/g, (m) => iso(+m[3], MONTHS[m[2]], +m[1])],
  ];
  for (const [re, f] of res) {
    for (let m = re.exec(t); m; m = re.exec(t)) {
      const d = f(m);
      if (d) out.push({ at: m.index, end: m.index + m[0].length, date: d });
    }
  }
  return out.sort((a, b) => a.at - b.at);
}

const KINDS: [PaperKind, RegExp][] = [
  ["passport", /ho chieu|passport/],
  ["visa", /\bvisa\b|thi thuc/],
  ["bhyt", /bao hiem y te|the bhyt|\bbhyt\b/],
  ["insurance", /bao hiem (bat buoc )?(trach nhiem dan su|tnds|xe)|xe co gioi|chu xe co gioi|bao hiem vat chat xe/],
  ["inspection", /dang kiem|kiem dinh (an toan ky thuat|atkt)|chung nhan kiem dinh/],
  ["license", /giay phep lai xe|bang lai|driv(er'?s|ing) licen[cs]e/],
  ["cccd", /can cuoc|citizen identity|identity card|cmnd|chung minh nhan dan/],
  ["contract", /hop dong/],
];

const EXPIRY_LABELS = /co gia tri den|gia tri su dung den|co gia tri su dung den|date of expiry|expiry date|expires?( on)?|valid until|ngay het han|het han( ngay| vao)?|co hieu luc den|hieu luc den|thoi han (bao hiem|hop dong)?[^0-9]{0,40}den( ngay)?|den het ngay|den ngay/g;
const NO_EXPIRY = /khong thoi han|vo thoi han|khong xac dinh thoi han|indefinite/;

export interface Detected {
  kind: PaperKind;
  expires: string | null;
  /** The text says it never expires. */
  noExpiry: boolean;
  /** true = the date sat right after an expiry label; false = best guess (latest date) — ask the user. */
  sure: boolean;
}

/** Read a paper's kind and expiry date from its text (and file name). */
export function detectPaper(text: string, fileName = ""): Detected | null {
  const t = fold(`${fileName} \n ${text}`);
  const kind = KINDS.find(([, re]) => re.test(t))?.[0] ?? null;
  const dates = findDates(t);
  // A date right after an expiry label wins; the last such label is usually the "đến" end of "từ … đến …".
  let labeled: string | null = null;
  for (const m of t.matchAll(EXPIRY_LABELS)) {
    const end = (m.index ?? 0) + m[0].length;
    const d = dates.find((x) => x.at >= end && x.at - end <= 40);
    if (d && (!labeled || d.date > labeled)) labeled = d.date;
  }
  // "từ 05/12/2025 đến 05/12/2026", "từ 10 giờ 00 ngày … đến 10 giờ 00 ngày …", "01/01/2026 - 31/12/2026".
  for (let i = 0; i + 1 < dates.length; i++) {
    const between = t.slice(dates[i].end, dates[i + 1].at);
    if (between.length <= 32 && /(\bden\b|\s[-–~]\s?|^[-–~])/.test(between) && dates[i + 1].date > dates[i].date) {
      if (!labeled || dates[i + 1].date > labeled) labeled = dates[i + 1].date;
    }
  }
  const noExpiry = !labeled && NO_EXPIRY.test(t);
  if (!kind && !labeled && !noExpiry) return null;
  if (labeled) return { kind: kind ?? "other", expires: labeled, noExpiry: false, sure: true };
  if (noExpiry) return { kind: kind ?? "other", expires: null, noExpiry: true, sure: true };
  // Known paper, no label read (OCR noise): the latest date is usually the expiry — but ask.
  const latest = dates.map((d) => d.date).sort().pop() ?? null;
  return { kind: kind!, expires: latest, noExpiry: false, sure: false };
}

/** Whole days from `today` (YYYY-MM-DD) to `date`. Negative = already expired. */
export function daysLeft(date: string, today: string): number {
  return Math.round((Date.parse(`${date}T00:00:00Z`) - Date.parse(`${today}T00:00:00Z`)) / 86_400_000);
}

export type PaperStatus = "expired" | "soon" | "upcoming" | "ok" | "never";

export function statusOf(p: Paper, today: string): PaperStatus {
  if (!p.expires) return "never";
  const d = daysLeft(p.expires, today);
  if (d < 0) return "expired";
  if (d <= REMIND_DAYS[p.kind][1]) return "soon";
  if (d <= REMIND_DAYS[p.kind][0]) return "upcoming";
  return "ok";
}

/** "Còn 12 ngày", "Hết hạn hôm nay", "Đã hết hạn 3 ngày", "Không thời hạn". */
export function leftText(p: Paper, today: string): string {
  if (!p.expires) return "Không thời hạn";
  const d = daysLeft(p.expires, today);
  if (d < 0) return `Đã hết hạn ${-d} ngày`;
  if (d === 0) return "Hết hạn hôm nay";
  if (d === 1) return "Hết hạn ngày mai";
  if (d < 60) return `Còn ${d} ngày`;
  const months = Math.floor(d / 30);
  return months < 24 ? `Còn khoảng ${months} tháng` : `Còn khoảng ${Math.floor(d / 365)} năm`;
}

/** dd/mm/yyyy for people. */
export function viDate(isoDate: string): string {
  const [y, m, d] = isoDate.split("-");
  return `${d}/${m}/${y}`;
}

/** Parse what a person types: "15/8/2031", "15-08-2031", "2031-08-15". */
export function parseUserDate(s: string): string | null {
  const t = s.trim();
  const a = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(t);
  if (a) return iso(+a[1], +a[2], +a[3]);
  return findDates(t)[0]?.date ?? null;
}

/** Reminders that are due now: the tightest threshold reached and not yet shown, one per paper. */
export function dueReminders(papers: Paper[], today: string): { paper: Paper; threshold: number; days: number }[] {
  const out: { paper: Paper; threshold: number; days: number }[] = [];
  for (const p of papers) {
    if (!p.expires) continue;
    const days = daysLeft(p.expires, today);
    if (days < -30) continue; // long expired: the list shows it, no more pings
    const reached = REMIND_DAYS[p.kind].filter((th) => days <= th);
    if (!reached.length) continue;
    const th = Math.min(...reached);
    if (!(p.notified ?? []).includes(th)) out.push({ paper: p, threshold: th, days });
  }
  return out;
}

export function reminderText(r: { paper: Paper; days: number }): { title: string; body: string } {
  const what = r.paper.label || KIND_LABEL[r.paper.kind];
  const when = r.days < 0 ? `đã hết hạn ${-r.days} ngày` : r.days === 0 ? "hết hạn hôm nay" : `còn ${r.days} ngày là hết hạn (${viDate(r.paper.expires!)})`;
  return { title: `${KIND_ICON[r.paper.kind]} ${what} ${when}`, body: RENEW_HINT[r.paper.kind] };
}

/** File names that look like papers with an expiry (to suggest from the computer). */
export const PAPER_NAME = /cccd|can ?cuoc|cmnd|ho ?chieu|passport|bang ?lai|gplx|giay phep lai|bao ?hiem|bhyt|dang ?kiem|visa|thi ?thuc|hop ?dong/;

/** Today as YYYY-MM-DD in Vietnam (UTC+7). */
export function todayVN(now = Date.now()): string {
  return new Date(now + 7 * 3600_000).toISOString().slice(0, 10);
}

// ---- Lịch trên điện thoại (.ics) ----------------------------------------------
// One all-day event on each expiry date, with alarms at 9:00 on the reminder days, so the
// phone reminds even when the computer is off. Works with iPhone Calendar, Google Calendar,
// Samsung Calendar, Outlook. Only the label and the date go in — no ID numbers.

/** Escape TEXT per RFC 5545. */
function icsText(s: string): string {
  return s.replace(/\\/g, "\\\\").replace(/;/g, "\\;").replace(/,/g, "\\,").replace(/\r?\n/g, "\\n");
}

/** Fold lines at 75 octets (UTF-8), never splitting a character. */
function icsFold(line: string): string {
  const enc = new TextEncoder();
  const out: string[] = [];
  let cur = "";
  let bytes = 0;
  for (const ch of line) {
    const n = enc.encode(ch).length;
    const limit = out.length ? 74 : 75; // continuation lines start with a space
    if (bytes + n > limit) {
      out.push(cur);
      cur = "";
      bytes = 0;
    }
    cur += ch;
    bytes += n;
  }
  out.push(cur);
  return out.join("\r\n ");
}

function addDay(iso: string): string {
  return new Date(Date.parse(`${iso}T00:00:00Z`) + 86_400_000).toISOString().slice(0, 10);
}

/** 9:00 on the day `days` before an all-day event: -(days×24h − 9h). */
export function alarmTrigger(days: number): string {
  if (days <= 0) return "PT9H";
  const hours = days * 24 - 9;
  const d = Math.floor(hours / 24);
  const h = hours % 24;
  return `-P${d ? `${d}D` : ""}${h ? `T${h}H` : ""}`.replace(/^-P$/, "-PT0H");
}

export function toIcs(list: Paper[], now = Date.now()): string {
  const stamp = new Date(now).toISOString().replace(/[-:]/g, "").replace(/\.\d+Z$/, "Z");
  const lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//BIZZTALK//Giay to va han//VI", "CALSCALE:GREGORIAN", "METHOD:PUBLISH", "X-WR-CALNAME:Giấy tờ & hạn (BIZZTALK)", "X-WR-TIMEZONE:Asia/Ho_Chi_Minh"];
  for (const p of list) {
    if (!p.expires) continue;
    const what = p.label || KIND_LABEL[p.kind];
    const day = p.expires.replace(/-/g, "");
    lines.push(
      "BEGIN:VEVENT",
      `UID:${p.id}@bizztalk`,
      `DTSTAMP:${stamp}`,
      `DTSTART;VALUE=DATE:${day}`,
      `DTEND;VALUE=DATE:${addDay(p.expires).replace(/-/g, "")}`,
      `SUMMARY:${icsText(`${KIND_ICON[p.kind]} ${what} hết hạn`)}`,
      `DESCRIPTION:${icsText(`${what} hết hạn ngày ${viDate(p.expires)}.\n${RENEW_HINT[p.kind]}`)}`,
      "TRANSP:TRANSPARENT",
    );
    for (const d of [...REMIND_DAYS[p.kind], 0]) {
      const when = d === 0 ? "hôm nay" : `còn ${d} ngày`;
      lines.push("BEGIN:VALARM", "ACTION:DISPLAY", `TRIGGER:${alarmTrigger(d)}`, `DESCRIPTION:${icsText(`${what}: ${when} là hết hạn`)}`, "END:VALARM");
    }
    lines.push("END:VEVENT");
  }
  lines.push("END:VCALENDAR");
  return lines.map(icsFold).join("\r\n") + "\r\n";
}
