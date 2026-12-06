// Pure helpers for "Cập nhật ngay" (no I/O, tested in update.test.mjs).

/** Plain-Vietnamese message for an update error from the core. */
export function updateErrorText(err: string): string {
  const e = err.toLowerCase();
  if (err.includes("CHUYEN_VAO_APPLICATIONS"))
    return "BIZZTALK đang chạy thẳng từ file tải về nên máy Mac không cho tự cập nhật. Hãy kéo BIZZTALK vào thư mục Ứng dụng (Applications), mở lại từ đó rồi bấm Cập nhật.";
  if (err.includes("CHUA_CAU_HINH")) return "Bản này chưa hỗ trợ tự cập nhật. Bấm “Tải bản mới” để tải về cài đè lên.";
  if (e.includes("signature") || e.includes("minisign") || e.includes("chữ ký"))
    return "File tải về không khớp chữ ký của BIZZTALK nên app KHÔNG cài, để bảo vệ máy bạn. Thử lại sau, hoặc tải từ trang phát hành chính thức.";
  if (e.includes("permission") || e.includes("denied") || e.includes("access is denied"))
    return "Máy không cho ghi đè thư mục cài đặt. Hãy tải bản mới và cài bằng tay (dữ liệu vẫn được giữ nguyên).";
  if (e.includes("timed out") || e.includes("timeout") || e.includes("network") || e.includes("dns") || e.includes("connect") || e.includes("request"))
    return "Mạng chập chờn nên chưa tải xong. Kiểm tra Wi-Fi rồi thử lại.";
  return "Chưa cập nhật được. Thử lại sau, hoặc bấm “Tải bản mới” để cài bằng tay — dữ liệu vẫn được giữ nguyên.";
}

/** 0–100, or null when the size is unknown. */
export function progressPct(done: number, total: number | null): number | null {
  if (!total || total <= 0) return null;
  return Math.max(0, Math.min(100, Math.round((done / total) * 100)));
}

/** "12,4 / 85,0 MB" — Vietnamese decimal comma. */
export function mbText(done: number, total: number | null): string {
  const mb = (b: number) => (b / 1048576).toFixed(1).replace(".", ",");
  return total ? `${mb(done)} / ${mb(total)} MB` : `${mb(done)} MB`;
}

/** Check at most once a day; `last` is a Unix ms timestamp (0 = never). */
export function dueForCheck(last: number, now = Date.now()): boolean {
  return !last || now - last >= 20 * 3600 * 1000 || now < last;
}
