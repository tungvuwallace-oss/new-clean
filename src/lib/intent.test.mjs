import { parseIntent, intentFromAi } from "./intent.ts";
const cases = [
  ["Dọn file trùng trong Tải về", "clean", { place: "downloads", view: "dupes" }],
  ["nén pdf dưới 1,5MB", "pdfsmall", { opts: { target: 1572864 } }],
  ["giảm pdf còn 500kb để nộp", "pdfsmall", { opts: { target: 512000 } }],
  ["đóng dấu “Chỉ dùng để nộp hồ sơ vay vốn”", "watermark", { opts: { text: "Chỉ dùng để nộp hồ sơ vay vốn" } }],
  ["đóng dấu chữ: Bản sao nộp ngân hàng", "watermark", { opts: { text: "Bản sao nộp ngân hàng" } }],
  ["tìm ảnh mờ trên màn hình nền", "clean", { place: "desktop", view: "blurry" }],
  ["xoá ảnh chụp màn hình", "clean", { view: "shots" }],
  ["ảnh quá tối", "clean", { view: "dark" }],
  ["ảnh gần giống nhau trong thư viện ảnh", "clean", { place: "pictures", view: "similar" }],
  ["file nào chiếm chỗ nhất trong Tải về", "clean", { place: "downloads", view: "big" }],
  ["xoá thư mục rỗng", "clean", { view: "empty" }],
  ["dọn ảnh trùng trong zalo", "zalo", { view: "dupes" }],
  ["mở file nén", "unzip"],
  ["nhắc hạn bảo hiểm xe", "papers"],
  ["CCCD của tôi khi nào hết hạn", "papers"],
  ["lịch đăng kiểm ô tô", "papers"],
  ["làm hồ sơ online dưới 1MB", "dossier", { opts: { target: 1048576 } }],
  ["dọn màn hình nền", "clean", { place: "desktop" }],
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
  ["tìm file hợp đồng thuê nhà", "search", { q: "hop dong thue nha" }],
  ["file báo cáo quý 3 ở đâu", "search", { q: "bao cao quy 3" }],
  ["tìm bảng lương tháng 10 trong máy", "search", { q: "bang luong thang 10" }],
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
const sub = (a, b) => Object.entries(b).every(([k, v]) => (v && typeof v === "object" ? a && sub(a[k], v) : a?.[k] === v));
for (const [q, want, extra] of cases) {
  const r = parseIntent(q);
  const got = r.kind === "tool" ? r.mode : r.kind === "section" ? r.section : r.kind;
  if (got !== want || (extra && !sub(r, extra))) { fail++; console.log("FAIL", JSON.stringify(q), "→", JSON.stringify(r), "want", want, JSON.stringify(extra ?? {})); }
}
const ai = [
  [{ action: "pdf_compress", size_mb: 1.5 }, "pdfsmall", { opts: { target: 1572864 } }],
  [{ action: "watermark", text: "Bản sao" }, "watermark", { opts: { text: "Bản sao" } }],
  [{ action: "clean", place: "desktop", view: "blurry" }, "clean", { place: "desktop", view: "blurry" }],
  [{ action: "clean", place: "/etc", view: "rm -rf" }, "clean", {}],
  [{ action: "delete_everything" }, "unknown"],
  [{ action: "ask_documents" }, "unknown"],
  [{ action: "pdf_compress", size_mb: -3 }, "pdfsmall"],
  ["not json", "unknown"],
];
for (const [v, want, extra] of ai) {
  const r = intentFromAi(v);
  const got = r.kind === "tool" ? r.mode : r.kind === "section" ? r.section : r.kind;
  const bad = (r.kind === "clean" && ((r.place && !["downloads","desktop","documents","pictures"].includes(r.place)) || (r.view && r.view === "rm -rf"))) || (want === "pdfsmall" && !extra && r.opts);
  if (got !== want || bad || (extra && !sub(r, extra))) { fail++; console.log("FAIL ai", JSON.stringify(v), "→", JSON.stringify(r)); }
}
console.log(`${cases.length + ai.length - fail}/${cases.length + ai.length} pass`);
process.exit(fail ? 1 : 0);
