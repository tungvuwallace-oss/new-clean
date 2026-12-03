import { parseIntent } from "./intent.ts";
const cases = [
  ["Dọn file trùng trong Tải về", "clean"],
  ["Chuyển file Word sang PDF", "office"],
  ["gộp 2 file pdf", "merge"],
  ["Tách PDF thành từng trang", "split"],
  ["xoay pdf", "rotate"],
  ["Giảm dung lượng PDF để gửi email", "pdfsmall"],
  ["nén pdf", "pdfsmall"],
  ["ảnh chụp giấy tờ thành pdf", "dossier"],
  ["gộp ảnh thành pdf", "img2pdf"],
  ["giảm dung lượng ảnh", "shrink"],
  ["nén thư mục Hồ sơ", "zip"],
  ["giải nén file zip", "unzip"],
  ["Sắp xếp tài liệu học kỳ này giúp tôi", "topics"],
  ["Tìm hiểu hợp đồng thuê nhà nói gì", "unknown"],
  ["", "unknown"],
  ["tổng hợp hoá đơn điện tử tháng 11", "invoice"],
  ["gửi ảnh từ điện thoại vào máy", "transfer"],
  ["cất CCCD vào két sắt", "vault"],
  ["dọn zalo giúp tôi", "zalo"],
  ["nén file pdf cho nhẹ", "pdfsmall"],
  ["nén file ảnh", "shrink"],
  ["đóng dấu bản sao CCCD", "watermark"],
  ["Làm hồ sơ nộp dịch vụ công", "dossier"],
  ["chụp giấy tờ thành pdf", "dossier"],
  ["nén PDF dưới 2 MB", "pdfsmall"],
];
let fail = 0;
for (const [q, want] of cases) {
  const r = parseIntent(q);
  const got = r.kind === "tool" ? r.mode : r.kind === "section" ? r.section : r.kind;
  if (got !== want) { fail++; console.log("FAIL", JSON.stringify(q), "→", got, "want", want); }
}
console.log(`${cases.length - fail}/${cases.length} pass`);
process.exit(fail ? 1 : 0);
