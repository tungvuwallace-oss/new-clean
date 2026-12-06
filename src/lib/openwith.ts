// What BIZZTALK offers for files opened with it from Finder / File Explorer.
// Only actions that fit EVERY opened file are shown, most useful first.

export type OpenAction =
  | { kind: "tool"; tool: string; mode: string; icon: string; label: string; hint: string }
  | { kind: "ask"; icon: string; label: string; hint: string }
  | { kind: "reveal"; icon: string; label: string; hint: string };

type Kind = "pdf" | "office" | "image" | "archive" | "other";

export function kindOf(path: string): Kind {
  const ext = (path.split(".").pop() ?? "").toLowerCase();
  if (ext === "pdf") return "pdf";
  if (["doc", "docx", "xls", "xlsx", "ppt", "pptx"].includes(ext)) return "office";
  if (["jpg", "jpeg", "png", "heic", "heif", "webp"].includes(ext)) return "image";
  if (["zip", "7z", "tar", "gz", "tgz"].includes(ext)) return "archive";
  return "other";
}

const tool = (t: string, mode: string, icon: string, label: string, hint: string, fits: Kind[], min = 1, max = Infinity) => ({
  a: { kind: "tool" as const, tool: t, mode, icon, label, hint },
  fits,
  min,
  max,
});

const TOOLS = [
  tool("pdfsmall", "pdfsmall", "🗜️", "Nén PDF cho nhẹ", "Để gửi email, nộp hồ sơ online", ["pdf"]),
  tool("office", "office", "📄", "Chuyển sang PDF", "Giữ nguyên bố cục, dễ gửi và in", ["office"]),
  tool("shrink", "shrink", "🖼️", "Giảm dung lượng ảnh", "Ảnh nhẹ hơn, gần như không đổi chất lượng", ["image"]),
  tool("img2pdf", "img2pdf", "📑", "Gộp ảnh thành PDF", "Mỗi ảnh một trang, theo thứ tự", ["image"]),
  tool("dossier", "dossier", "🪪", "Làm hồ sơ nộp online", "Làm nét, gộp PDF, nén dưới 2 MB", ["image"]),
  tool("pdf", "merge", "➕", "Gộp các PDF", "Thành một file theo thứ tự", ["pdf"], 2),
  tool("watermark", "watermark", "🔏", "Đóng dấu bản sao", "In chữ mờ để không ai dùng lại", ["pdf", "image"]),
  tool("pdf", "split", "✂️", "Tách từng trang", "Mỗi trang thành một file PDF", ["pdf"], 1, 1),
  tool("pdf", "rotate", "🔄", "Xoay trang", "Sửa trang bị ngược, bị nằm ngang", ["pdf"], 1, 1),
  tool("papers", "papers", "⏰", "Lưu hạn giấy tờ", "Đọc ngày hết hạn, nhắc trước khi hết", ["pdf", "image"], 1, 1),
  tool("invoice", "invoice", "🧾", "Sắp xếp hoá đơn", "Đọc số, ngày, tiền; xếp theo tháng + Excel", ["pdf"]),
  tool("archive", "unzip", "📦", "Giải nén", "Ra thư mục ngay cạnh file nén", ["archive"]),
];

export function openWithActions(files: string[], canAsk: boolean): OpenAction[] {
  if (!files.length) return [];
  const kinds = new Set(files.map(kindOf));
  const out: OpenAction[] = [];
  const docs = [...kinds].every((k) => k === "pdf" || k === "office" || k === "image");
  if (canAsk && docs) {
    out.push({ kind: "ask", icon: "💬", label: files.length === 1 ? "Hỏi về file này" : "Hỏi về các file này", hint: "Tóm tắt, tìm ý, hỏi đáp — chạy trên máy" });
  }
  for (const t of TOOLS) {
    if ([...kinds].every((k) => t.fits.includes(k)) && files.length >= t.min && files.length <= t.max) out.push(t.a);
  }
  out.push({ kind: "reveal", icon: "📂", label: "Mở thư mục chứa file", hint: "Xem file nằm ở đâu trên máy" });
  return out;
}
