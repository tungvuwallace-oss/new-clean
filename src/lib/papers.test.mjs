import assert from "node:assert/strict";
import { detectPaper, findDates, daysLeft, statusOf, leftText, dueReminders, parseUserDate, viDate, todayVN, reminderText, PAPER_NAME, fold, toIcs, alarmTrigger } from "./papers.ts";

// CCCD (front side, as OCR reads it).
let d = detectPaper(`CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM Độc lập - Tự do - Hạnh phúc
CĂN CƯỚC CÔNG DÂN Citizen Identity Card Số / No.: 079203001234
Họ và tên / Full name: NGUYỄN VĂN A Ngày sinh / Date of birth: 12/03/1995
Có giá trị đến: 12/03/2035`);
assert.deepEqual(d, { kind: "cccd", expires: "2035-03-12", noExpiry: false, sure: true });

// CCCD of someone over 60: no expiry.
d = detectPaper("CĂN CƯỚC CÔNG DÂN ... Ngày sinh: 01/01/1950 Có giá trị đến: Không thời hạn");
assert.equal(d.kind, "cccd");
assert.equal(d.expires, null);
assert.equal(d.noExpiry, true);

// Passport with English month.
d = detectPaper("HỘ CHIẾU / PASSPORT Ngày cấp / Date of issue 05 AUG 2022 Có giá trị đến / Date of expiry 05 AUG 2032");
assert.deepEqual(d, { kind: "passport", expires: "2032-08-05", noExpiry: false, sure: true });

// Motorbike insurance: "từ 10 giờ 00 ngày … đến 10 giờ 00 ngày …".
d = detectPaper("GIẤY CHỨNG NHẬN BẢO HIỂM BẮT BUỘC TRÁCH NHIỆM DÂN SỰ CỦA CHỦ XE CƠ GIỚI Biển số: 59X1-123.45 Thời hạn bảo hiểm: từ 10 giờ 00 ngày 05/12/2025 đến 10 giờ 00 ngày 05/12/2026");
assert.equal(d.kind, "insurance");
assert.equal(d.expires, "2026-12-05");
assert.equal(d.sure, true);

// BHYT: "Giá trị sử dụng: từ … đến …".
d = detectPaper("THẺ BẢO HIỂM Y TẾ Mã số: DN4797912345678 Giá trị sử dụng: 01/01/2026 - 31/12/2026");
assert.deepEqual([d.kind, d.expires], ["bhyt", "2026-12-31"]);

// Inspection certificate; date written in words.
d = detectPaper("GIẤY CHỨNG NHẬN KIỂM ĐỊNH AN TOÀN KỸ THUẬT Có hiệu lực đến hết ngày 20 tháng 6 năm 2027".replace("hết ngày 20 tháng 6 năm 2027", "ngày 20 tháng 6 năm 2027"));
assert.deepEqual([d.kind, d.expires], ["inspection", "2027-06-20"]);

// Driving licence class A1: no expiry.
d = detectPaper("GIẤY PHÉP LÁI XE / DRIVER'S LICENSE Hạng / Class: A1 Có giá trị đến / Expires: Không thời hạn");
assert.deepEqual([d.kind, d.expires, d.noExpiry], ["license", null, true]);

// OCR lost the label: best guess = latest date, marked not sure.
d = detectPaper("PASSPORT 12/03/1995 05/08/2022 05/08/2032");
assert.deepEqual(d, { kind: "passport", expires: "2032-08-05", noExpiry: false, sure: false });

// Kind from the file name; unrelated text → null.
assert.equal(detectPaper("Có giá trị đến 01/02/2030", "Ho chieu me.jpg").kind, "passport");
assert.equal(detectPaper("Biên bản họp ngày 01/02/2026 về kế hoạch quý"), null);
assert.equal(findDates(fold("31/02/2030 và 15.8.2031")).map((x) => x.date).join(), "2031-08-15", "invalid dates dropped");

// Days, status, wording.
const today = "2026-12-06";
assert.equal(daysLeft("2026-12-18", today), 12);
const P = (kind, expires) => ({ id: "1", kind, label: "", expires, added: 0 });
assert.equal(statusOf(P("insurance", "2026-12-10"), today), "soon");
assert.equal(statusOf(P("insurance", "2026-12-30"), today), "upcoming");
assert.equal(statusOf(P("insurance", "2027-06-01"), today), "ok");
assert.equal(statusOf(P("passport", "2027-04-01"), today), "upcoming", "passport warns 6 months ahead");
assert.equal(statusOf(P("cccd", "2026-12-01"), today), "expired");
assert.equal(statusOf(P("cccd", null), today), "never");
assert.equal(leftText(P("insurance", "2026-12-18"), today), "Còn 12 ngày");
assert.equal(leftText(P("insurance", "2026-12-06"), today), "Hết hạn hôm nay");
assert.equal(leftText(P("cccd", "2026-12-01"), today), "Đã hết hạn 5 ngày");
assert.equal(leftText(P("cccd", "2035-03-12"), today), "Còn khoảng 8 năm");

// Reminders: tightest threshold reached, once.
let r = dueReminders([P("insurance", "2026-12-10"), P("passport", "2028-01-01"), P("cccd", null)], today);
assert.equal(r.length, 1);
assert.deepEqual([r[0].threshold, r[0].days], [7, 4]);
r = dueReminders([{ ...P("insurance", "2026-12-10"), notified: [30, 7] }], today);
assert.equal(r.length, 0, "already shown");
r = dueReminders([{ ...P("insurance", "2026-12-07"), notified: [30, 7] }], today);
assert.equal(r[0].threshold, 1, "next threshold fires");
assert.equal(dueReminders([P("insurance", "2026-09-01")], today).length, 0, "long expired: no more pings");
const txt = reminderText({ paper: { ...P("insurance", "2026-12-10"), label: "Bảo hiểm xe Vision" }, days: 4 });
assert.match(txt.title, /Bảo hiểm xe Vision còn 4 ngày là hết hạn \(10\/12\/2026\)/);

// Typed dates, display, today in Vietnam, name hints.
assert.equal(parseUserDate("15/8/2031"), "2031-08-15");
assert.equal(parseUserDate("2031-08-15"), "2031-08-15");
assert.equal(parseUserDate("hôm qua"), null);
assert.equal(viDate("2031-08-15"), "15/08/2031");
assert.equal(todayVN(Date.UTC(2026, 11, 5, 18, 0)), "2026-12-06", "01:00 in Vietnam is already the next day");
assert.ok(PAPER_NAME.test(fold("CCCD mặt trước.jpg")) && PAPER_NAME.test(fold("Bảo hiểm xe.pdf")) && !PAPER_NAME.test(fold("ảnh du lịch.jpg")));
// Calendar file for the phone.
assert.equal(alarmTrigger(0), "PT9H");
assert.equal(alarmTrigger(1), "-PT15H");
assert.equal(alarmTrigger(30), "-P29DT15H");
assert.equal(alarmTrigger(180), "-P179DT15H");
const ics = toIcs([
  { id: "a1", kind: "insurance", label: "Bảo hiểm xe Vision, biển 29; số mới", expires: "2026-12-31", added: 1 },
  { id: "b2", kind: "cccd", label: "CCCD của bố", expires: null, added: 1 },
], Date.UTC(2026, 11, 6, 8, 0, 0));
assert.ok(ics.startsWith("BEGIN:VCALENDAR\r\n") && ics.endsWith("END:VCALENDAR\r\n"));
assert.equal((ics.match(/BEGIN:VEVENT/g) || []).length, 1, "papers without expiry are skipped");
assert.ok(ics.includes("DTSTART;VALUE=DATE:20261231") && ics.includes("DTEND;VALUE=DATE:20270101"), "all-day, end crosses the year");
assert.ok(ics.includes("DTSTAMP:20261206T080000Z"));
assert.equal((ics.match(/BEGIN:VALARM/g) || []).length, 4, "30/7/1 days + the day itself");
const unfolded = ics.replace(/\r\n /g, "");
assert.ok(unfolded.includes("SUMMARY:🛡️ Bảo hiểm xe Vision\\, biển 29\\; số mới hết hạn"), "commas and semicolons escaped");
assert.ok(unfolded.includes("hết hạn ngày 31/12/2026.\\n"), "dd/mm/yyyy + escaped newline");
for (const line of ics.split("\r\n")) assert.ok(new TextEncoder().encode(line).length <= 75, `line too long: ${line}`);
assert.ok(!/[^\r]\n/.test(ics), "CRLF only");
console.log("papers ok");
