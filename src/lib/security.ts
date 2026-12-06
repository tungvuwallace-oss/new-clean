// "Kiểm tra bảo mật": turns the computer's answers into plain Vietnamese rows,
// each with what to do about it. Most important first.

export interface SecurityReport {
  disk_encryption: "on" | "off" | "unknown";
  api_key: "keychain" | "file" | "none";
  vault_exists: boolean;
  vault_unlocked: boolean;
  backup_days: number | null;
  backup_locked: boolean;
  loose_sensitive: number;
  transfer_running: boolean;
}

export type SecAction = "disk" | "vault" | "backup" | "update" | "transfer" | "papers" | null;

export interface SecItem {
  level: "ok" | "warn" | "info";
  title: string;
  detail: string;
  action: SecAction;
  actionLabel?: string;
}

export function securityItems(r: SecurityReport, os: "macos" | "windows" | "other", updateVersion: string | null = null, papers: { expired: number; soon: number } | null = null): SecItem[] {
  const out: SecItem[] = [];
  const diskName = os === "macos" ? "FileVault" : os === "windows" ? "Mã hoá thiết bị / BitLocker" : "mã hoá ổ đĩa";
  if (r.disk_encryption === "on") {
    out.push({ level: "ok", title: `Ổ đĩa đã được mã hoá (${diskName})`, detail: "Mất máy, người khác cũng không đọc được dữ liệu trên ổ.", action: null });
  } else if (r.disk_encryption === "off") {
    out.push({
      level: "warn",
      title: `Ổ đĩa CHƯA mã hoá — nên bật ${diskName}`,
      detail: "Nếu mất máy hoặc mang đi sửa, người khác tháo ổ ra là đọc được mọi giấy tờ. Bật một lần, máy vẫn chạy bình thường.",
      action: os === "other" ? null : "disk",
      actionLabel: "Mở cài đặt mã hoá",
    });
  } else {
    out.push({
      level: "info",
      title: "Chưa biết ổ đĩa có mã hoá không",
      detail: os === "windows" ? "Bản Windows Home có thể không có BitLocker; xem Cài đặt → Quyền riêng tư & bảo mật → Mã hoá thiết bị." : `Hãy kiểm tra ${diskName} trong cài đặt hệ thống.`,
      action: os === "other" ? null : "disk",
      actionLabel: "Mở cài đặt mã hoá",
    });
  }

  if (r.loose_sensitive > 0) {
    out.push({
      level: "warn",
      title: `${r.loose_sensitive} giấy tờ nhạy cảm đang nằm ngoài két`,
      detail: "File có tên như CCCD, hộ chiếu, sao kê, hợp đồng… ở Màn hình nền, Tài liệu, Tải về. Cất vào két để khoá bằng mật khẩu.",
      action: "vault",
      actionLabel: "Xem và cất vào két",
    });
  } else {
    out.push({ level: "ok", title: "Không thấy giấy tờ nhạy cảm nằm lung tung", detail: "Đã xem Màn hình nền, Tài liệu, Tải về (theo tên file).", action: null });
  }

  if (r.vault_unlocked) {
    out.push({ level: "info", title: "Két sắt đang mở", detail: "Két sẽ tự khoá sau 5 phút không dùng.", action: null });
  } else if (!r.vault_exists) {
    out.push({ level: "info", title: "Chưa tạo két sắt", detail: "Két giữ CCCD, sao kê, hợp đồng bằng mật khẩu — kể cả khi người khác dùng máy bạn.", action: "vault", actionLabel: "Tạo két sắt" });
  }

  if (r.backup_days === null) {
    out.push({ level: "warn", title: "Chưa có bản sao lưu nào", detail: "Hỏng máy hay cài lại máy sẽ mất hội thoại, ghi chú, quy tắc sắp xếp. Sao lưu chỉ mất vài giây.", action: "backup", actionLabel: "Sao lưu ngay" });
  } else if (r.backup_days > 30) {
    out.push({ level: "warn", title: `Bản sao lưu gần nhất đã ${r.backup_days} ngày`, detail: "Nên sao lưu mỗi tháng một lần.", action: "backup", actionLabel: "Sao lưu ngay" });
  } else if (!r.backup_locked) {
    out.push({ level: "info", title: "Bản sao lưu gần nhất chưa đặt mật khẩu", detail: "Nếu chép sang USB hay lưu trên mạng, nên bật “Đặt mật khẩu cho bản sao lưu”.", action: "backup", actionLabel: "Sao lưu có mật khẩu" });
  } else {
    out.push({ level: "ok", title: r.backup_days === 0 ? "Đã sao lưu hôm nay, có mật khẩu" : `Đã sao lưu ${r.backup_days} ngày trước, có mật khẩu`, detail: "Dữ liệu của bạn có bản dự phòng an toàn.", action: null });
  }

  if (r.api_key === "file") {
    out.push({ level: "info", title: "API key đang nằm trong file", detail: "Máy này không có kho mật khẩu của hệ điều hành; file chỉ tài khoản của bạn đọc được.", action: null });
  } else if (r.api_key === "keychain") {
    out.push({ level: "ok", title: "API key cất trong kho mật khẩu của máy", detail: os === "macos" ? "Keychain của macOS." : "Credential Manager của Windows.", action: null });
  }

  if (r.transfer_running) {
    out.push({ level: "info", title: "Đang mở chuyển file qua Wi-Fi", detail: "Tắt khi không dùng (tự tắt sau 15 phút). Không dùng trên Wi-Fi công cộng.", action: "transfer", actionLabel: "Xem" });
  }

  if (papers && papers.expired > 0) {
    out.push({ level: "warn", title: `${papers.expired} giấy tờ đã hết hạn`, detail: "Giấy tờ hết hạn có thể bị từ chối khi làm thủ tục, hoặc bị phạt (bảo hiểm xe, đăng kiểm).", action: "papers", actionLabel: "Xem giấy tờ" });
  } else if (papers && papers.soon > 0) {
    out.push({ level: "warn", title: `${papers.soon} giấy tờ sắp hết hạn`, detail: "Nên làm lại sớm để không bị gián đoạn.", action: "papers", actionLabel: "Xem giấy tờ" });
  }

  if (updateVersion) {
    out.push({ level: "warn", title: `Có bản mới ${updateVersion}`, detail: "Bản mới thường có sửa lỗi bảo mật — nên cập nhật.", action: "update", actionLabel: "Cập nhật" });
  }

  const rank = { warn: 0, info: 1, ok: 2 } as const;
  return out.sort((a, b) => rank[a.level] - rank[b.level]);
}

/// "4/5 mục an toàn" style summary.
export function securityScore(items: SecItem[]): { ok: number; total: number } {
  const counted = items.filter((i) => i.level !== "info");
  return { ok: counted.filter((i) => i.level === "ok").length, total: counted.length };
}

/// The OS page where disk encryption is turned on.
export function diskSettingsUrl(os: "macos" | "windows"): string {
  return os === "macos" ? "x-apple.systempreferences:com.apple.preference.security?FileVault" : "ms-settings:deviceencryption";
}
