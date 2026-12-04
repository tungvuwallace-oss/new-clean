import { isSummaryRequest, isFollowUp, splitParts, blocksToText, historyText, noTextReason, FULL_BUDGET, profileContext, docTypeLabel } from "./stores/docread.ts";
let fail = 0, n = 0;
const ok = (c, m) => { n++; if (!c) { fail++; console.log("FAIL", m); } };
for (const q of ["tóm tắt nội dung", "tấm hình nói về việc gì", "Tài liệu này nói về gì?", "nội dung chính của hợp đồng", "file này là gì", "summarize this", "ảnh này là giấy tờ gì?"])
  ok(isSummaryRequest(q), "summary: " + q);
for (const q of ["điều 5 quy định gì về phạt", "ai là bên A", "ngày ký hợp đồng"])
  ok(!isSummaryRequest(q), "not summary: " + q);
for (const q of ["còn điều 5?", "giải thích rõ hơn", "tại sao vậy", "ý đó là sao đó?"]) ok(isFollowUp(q), "follow-up: " + q);
for (const q of ["bên A trong hợp đồng thuê nhà là ai và địa chỉ ở đâu"]) ok(!isFollowUp(q), "not follow-up: " + q);
const txt = blocksToText([{ text: "Mở đầu", page: 1 }, { text: "tiếp", page: 1 }, { text: "Trang hai", page: 2 }]);
ok(txt.includes("[Trang 1]") && txt.includes("[Trang 2]") && txt.indexOf("[Trang 1]") < txt.indexOf("[Trang 2]"), "page markers");
const long = Array.from({ length: 300 }, (_, i) => `Đoạn ${i} ` + "x".repeat(200)).join("\n\n");
const parts = splitParts(long, 6000, 8);
ok(parts.length === 8 && parts.every((p) => p.length <= 6000), "split sampled to 8 parts ≤6000: " + parts.map((p) => p.length));
ok(parts[0].startsWith("Đoạn 0") && parts[7].includes("Đoạn 299"), "sampling covers start and end");
const small = splitParts("a\n\nb", 6000, 8);
ok(small.length === 1, "small text → one part");
const h = historyText([{ role: "user", text: "hỏi 1" }, { role: "assistant", text: "__overview_progress__:1:2" }, { role: "assistant", text: "đáp 1" }]);
ok(h === "Người dùng: hỏi 1\nTrợ lý: đáp 1", "history: " + JSON.stringify(h));
ok(noTextReason({ name: "IMG.png", kind: "image", text: "", error: null, path: "" }, false).includes("OCR"), "image without OCR explained");
ok(noTextReason({ name: "IMG.png", kind: "image", text: "", error: null, path: "" }, true).includes("không đọc được chữ"), "image with OCR but no text");
ok(FULL_BUDGET > 8000, "budget");
const card = profileContext("hd.pdf", { doc_type: "hop_dong", title: "Hợp đồng thuê nhà", summary: "Thuê nhà 1 năm.", date: "05/03/2025", parties: ["Nguyễn Văn An"], amounts: [], ids: ["12/2025"], deadlines: [], keywords: [] });
ok(card.startsWith("Hồ sơ “hd.pdf”: Hợp đồng — Hợp đồng thuê nhà (ngày 05/03/2025).") && card.includes("Các bên: Nguyễn Văn An") && card.includes("Số hiệu: 12/2025") && !card.includes("Số tiền"), "profile card: " + card);
ok(docTypeLabel("lạ") === "Tài liệu khác", "unknown type label");
console.log(`${n - fail}/${n} pass`);
process.exit(fail ? 1 : 0);
